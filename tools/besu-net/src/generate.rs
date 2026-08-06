use crate::config::{load_manifest, Manifest, NetworkConfig, Node};
use crate::constants;
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

pub fn render(cfg: &NetworkConfig, prepare_dirs: bool) -> Result<()> {
    cfg.validate()?;
    let metadata = cfg
        .root
        .join(constants::RUNTIME_DIR)
        .join(constants::TOPOLOGY_FILE);
    let requested = serde_json::json!({
        "validators": cfg.validators,
        "rpc_nodes": cfg.rpc_nodes,
        "chain_id": cfg.chain_id,
        "p2p_port": cfg.p2p_port,
        "subnet": cfg.subnet,
    });
    if metadata.exists() {
        let existing: Value = serde_json::from_str(&fs::read_to_string(&metadata)?)?;
        if existing != requested {
            bail!("existing generated topology differs; run destroy before creating a different network");
        }
        if !cfg.force {
            bail!("generated topology already exists; use --force to re-render or destroy first");
        }
    }
    if prepare_dirs {
        prepare_network(cfg)?;
    }
    let manifest = build_manifest(cfg)?;
    let besu = cfg.config_dir().join(constants::BESU_CONFIG_DIR);
    fs::write(
        cfg.root.join(constants::MANIFEST_FILE),
        serde_json::to_string_pretty(&manifest)?,
    )?;
    fs::write(cfg.root.join(constants::COMPOSE_FILE), compose_yaml(cfg)?)?;
    fs::write(cfg.root.join("Caddyfile.generated"), caddyfile(&manifest))?;
    fs::write(
        cfg.root.join("prometheus.generated.yml"),
        prometheus(&manifest),
    )?;
    let provisioning = cfg
        .root
        .join(constants::GRAFANA_RUNTIME_DIR)
        .join("provisioning/datasources");
    fs::create_dir_all(&provisioning)?;
    fs::write(provisioning.join("prometheus.yml"), grafana_datasource())?;
    let dashboards = cfg
        .root
        .join(constants::GRAFANA_RUNTIME_DIR)
        .join("provisioning/dashboards");
    fs::create_dir_all(&dashboards)?;
    fs::create_dir_all(
        cfg.root
            .join(constants::GRAFANA_RUNTIME_DIR)
            .join("dashboards"),
    )?;
    fs::write(dashboards.join("default.yml"), grafana_dashboard_provider())?;
    fs::write(
        cfg.root
            .join(constants::GRAFANA_RUNTIME_DIR)
            .join("dashboards/besu.json"),
        grafana_dashboard(),
    )?;
    fs::write(
        cfg.root.join(constants::OBSERVER_COMPOSE_FILE),
        observer_compose_yaml(cfg),
    )?;
    fs::write(
        besu.join(constants::STATIC_NODES_BASENAME),
        static_nodes(cfg)?,
    )?;
    fs::write(
        besu.join(constants::GENERATED_CONFIG_BASENAME),
        besu_config(cfg),
    )?;
    let runtime = cfg.root.join(constants::RUNTIME_DIR);
    fs::create_dir_all(&runtime)?;
    fs::write(
        runtime.join(constants::TOPOLOGY_FILE),
        serde_json::to_string_pretty(&requested)?,
    )?;
    if !besu.join(constants::ENV_FILE).exists() {
        fs::write(
            besu.join(constants::ENV_FILE),
            "# Generated runtime environment\n",
        )?;
    }
    println!(
        "Generated {} validators and {} RPC nodes",
        cfg.validators, cfg.rpc_nodes
    );
    Ok(())
}

fn prepare_network(cfg: &NetworkConfig) -> Result<()> {
    let besu = cfg.config_dir().join(constants::BESU_CONFIG_DIR);
    let network_files = besu.join(constants::NETWORK_FILES_DIR);
    if network_files.exists() {
        fs::remove_dir_all(&network_files)?;
    }
    if cfg.nodes_dir().exists() {
        let has_existing = fs::read_dir(cfg.nodes_dir())?.next().is_some();
        if has_existing && !cfg.force {
            bail!("generated node data already exists; use --force or destroy first");
        }
        fs::remove_dir_all(cfg.nodes_dir())?;
    }
    fs::create_dir_all(&network_files)?;
    fs::create_dir_all(cfg.nodes_dir())?;
    let mut value: Value =
        serde_json::from_str(&fs::read_to_string(besu.join("qbftConfigFile.json"))?)?;
    value["genesis"]["config"]["chainId"] = Value::from(cfg.chain_id);
    value["blockchain"]["nodes"]["count"] = Value::from(cfg.validators);
    let runtime = cfg.root.join(constants::RUNTIME_DIR);
    fs::create_dir_all(&runtime)?;
    let qbft = runtime.join("qbftConfig.generated.json");
    fs::write(&qbft, serde_json::to_vec_pretty(&value)?)?;
    run(
        &cfg.besu_bin(),
        &[
            "operator",
            "generate-blockchain-config",
            "--config-file",
            qbft.to_string_lossy().as_ref(),
            constants::TO_FLAG,
            network_files.to_string_lossy().as_ref(),
            "--private-key-file-name",
            constants::KEY_FILE,
        ],
    )?;
    fs::copy(
        network_files.join(constants::GENESIS_FILE),
        besu.join(constants::GENESIS_FILE),
    )?;
    let mut key_dirs = fs::read_dir(network_files.join(constants::KEYS_DIR))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect::<Vec<_>>();
    key_dirs.sort();
    if key_dirs.len() != cfg.validators as usize {
        bail!(
            "Besu generated {} validator keys, expected {}",
            key_dirs.len(),
            cfg.validators
        );
    }
    for (index, source) in key_dirs.iter().enumerate() {
        let dest = cfg
            .nodes_dir()
            .join(constants::validator_id(u16::try_from(index + 1)?));
        fs::create_dir_all(&dest)?;
        fs::copy(
            source.join(constants::KEY_FILE),
            dest.join(constants::KEY_FILE),
        )?;
        fs::copy(
            source.join(constants::PUBLIC_KEY_FILE),
            dest.join(constants::PUBLIC_KEY_FILE),
        )?;
    }
    for index in 1..=cfg.rpc_nodes {
        let dest = cfg.nodes_dir().join(constants::rpc_id(index));
        fs::create_dir_all(&dest)?;
        fs::write(
            dest.join(constants::KEY_FILE),
            command_output("openssl", &["rand", "-hex", "32"])?,
        )?;
    }
    Ok(())
}

fn build_manifest(cfg: &NetworkConfig) -> Result<Manifest> {
    let mut nodes = Vec::new();
    let runtime = cfg.root.join(constants::RUNTIME_DIR);
    for index in 1..=cfg.validators {
        let id = constants::validator_id(index);
        let dir = cfg.nodes_dir().join(&id);
        let address_file = runtime.join(format!("{id}.address"));
        run(
            &cfg.besu_bin(),
            &[
                constants::PUBLIC_KEY_COMMAND,
                "export-address",
                constants::NODE_PRIVATE_KEY_FLAG,
                dir.join(constants::KEY_FILE).to_string_lossy().as_ref(),
                constants::TO_FLAG,
                address_file.to_string_lossy().as_ref(),
            ],
        )?;
        let address = fs::read_to_string(address_file)?;
        let enode = fs::read_to_string(dir.join(constants::PUBLIC_KEY_FILE))?
            .trim()
            .trim_start_matches(constants::HEX_PREFIX)
            .to_owned();
        nodes.push(Node {
            id: id.clone(),
            display_name: id.clone(),
            role: constants::VALIDATOR_ROLE.into(),
            validator_address: Some(address.trim().into()),
            enode_id: Some(format!("{}{enode}", constants::HEX_PREFIX)),
            rpc_url: format!("{}{id}", constants::RPC_PATH_PREFIX),
            ws_url: format!("{}{id}", constants::WS_PATH_PREFIX),
        });
    }
    for index in 1..=cfg.rpc_nodes {
        let id = constants::rpc_id(index);
        let dir = cfg.nodes_dir().join(&id);
        let public_file = runtime.join(format!("{id}.pub"));
        run(
            &cfg.besu_bin(),
            &[
                constants::PUBLIC_KEY_COMMAND,
                "export",
                constants::NODE_PRIVATE_KEY_FLAG,
                dir.join(constants::KEY_FILE).to_string_lossy().as_ref(),
                constants::TO_FLAG,
                public_file.to_string_lossy().as_ref(),
            ],
        )?;
        let enode = fs::read_to_string(public_file)?
            .trim()
            .trim_start_matches(constants::HEX_PREFIX)
            .to_owned();
        nodes.push(Node {
            id: id.clone(),
            display_name: id.clone(),
            role: constants::RPC_ROLE.into(),
            validator_address: None,
            enode_id: Some(format!("{}{enode}", constants::HEX_PREFIX)),
            rpc_url: format!("{}{id}", constants::RPC_PATH_PREFIX),
            ws_url: format!("{}{id}", constants::WS_PATH_PREFIX),
        });
    }
    Ok(Manifest {
        schema_version: 1,
        chain_id: cfg.chain_id,
        nodes,
    })
}

fn run(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program)
        .args(args)
        .status()
        .with_context(|| format!("run {program}"))?;
    if !status.success() {
        bail!("{program} failed with {status}");
    }
    Ok(())
}
fn command_output(program: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("run {program}"))?;
    if !output.status.success() {
        bail!("{program} failed with {}", output.status);
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}
pub fn read_manifest(root: &Path) -> Result<Manifest> {
    load_manifest(root)
}
pub fn check(root: &Path) -> Result<()> {
    let m = load_manifest(root)?;
    if m.nodes.is_empty() {
        bail!("manifest has no nodes");
    }
    if !root.join(constants::COMPOSE_FILE).exists() {
        bail!("missing generated Compose file");
    }
    println!("OK: chain {} with {} nodes", m.chain_id, m.nodes.len());
    Ok(())
}
fn static_nodes(cfg: &NetworkConfig) -> Result<String> {
    let runtime = cfg.root.join(constants::RUNTIME_DIR);
    let mut entries = Vec::with_capacity((cfg.validators + cfg.rpc_nodes) as usize);

    for index in 1..=cfg.validators {
        let id = constants::validator_id(index);
        let key_path = cfg.nodes_dir().join(&id).join(constants::PUBLIC_KEY_FILE);
        entries.push(enode_entry(&id, &key_path, cfg.p2p_port)?);
    }
    for index in 1..=cfg.rpc_nodes {
        let id = constants::rpc_id(index);
        let key_path = runtime.join(format!("{id}.pub"));
        entries.push(enode_entry(&id, &key_path, cfg.p2p_port)?);
    }

    Ok(format!("[\n{}\n]\n", entries.join(",\n")))
}

fn enode_entry(id: &str, key_path: &Path, p2p_port: u16) -> Result<String> {
    let key = fs::read_to_string(key_path)
        .with_context(|| format!("read public key for {id} from {}", key_path.display()))?;
    Ok(format!(
        "  \"enode://{}@{}:{}\"",
        key.trim().trim_start_matches(constants::HEX_PREFIX),
        id,
        p2p_port
    ))
}

fn compose_yaml(cfg: &NetworkConfig) -> Result<String> {
    let subnet = cfg.subnet.clone();
    let mut out = String::from("x-besu-def: &besu-def\n  restart: on-failure\n  image: hyperledger/besu:${BESU_VERSION:-26.7.0}\n  env_file: [./config/besu/.env]\n  entrypoint:\n    - /bin/bash\n    - -c\n    - |\n      /opt/besu/bin/besu --config-file=/config/config.toml --Xdns-enabled=true --p2p-host=$$BESU_P2P_HOST --nat-method=DOCKER --profile=ENTERPRISE\n\nservices:\n");
    for i in 1..=cfg.validators {
        out.push_str(&service_block(
            cfg,
            &constants::validator_id(i),
            i + 10,
            false,
        )?);
    }
    for i in 1..=cfg.rpc_nodes {
        out.push_str(&service_block(
            cfg,
            &constants::rpc_id(i),
            cfg.validators + i + 10,
            true,
        )?);
    }
    out.push_str(&format!("  prometheus:\n    image: prom/prometheus:latest\n    ports: [\"127.0.0.1:9090:9090\"]\n    volumes:\n      - ./prometheus.generated.yml:/etc/prometheus/prometheus.yml:ro\n    networks: [test-besu-network]\n  grafana:\n    image: grafana/grafana:latest\n    user: \"0:0\"\n    ports: [\"127.0.0.1:3000:3000\"]\n    volumes:\n      - ./.runtime/grafana:/var/lib/grafana\n      - ./.runtime/grafana/provisioning:/etc/grafana/provisioning:ro\n    networks: [test-besu-network]\n  visualizer-gateway:\n    image: caddy:2.10-alpine\n    ports: [\"127.0.0.1:8080:80\"]\n    volumes:\n      - ./visualizer/dist:/srv:ro\n      - ./config/network-manifest.json:/srv/network-manifest.json:ro\n      - ./Caddyfile.generated:/etc/caddy/Caddyfile:ro\n    networks: [test-besu-network]\nnetworks:\n  test-besu-network:\n    name: test-besu-network\n    driver: bridge\n    ipam:\n      config:\n        - subnet: {subnet}\n"));
    Ok(out)
}
fn service_block(cfg: &NetworkConfig, id: &str, ordinal: u16, rpc: bool) -> Result<String> {
    let ip = cfg.node_ip(ordinal)?;
    let mut s = format!("  {id}:\n    <<: *besu-def\n    container_name: {id}\n    environment:\n      SERVICE_NAME: {id}\n      BESU_P2P_HOST: {ip}\n    volumes:\n      - ./config/besu/config.generated.toml:/config/config.toml:ro\n      - ./config/besu/genesis.json:/config/genesis.json:ro\n      - ./config/besu/static-nodes.json:/config/static-nodes.json:ro\n      - ./config/nodes/{id}:/data\n    networks:\n      test-besu-network:\n        ipv4_address: {ip}\n");
    if rpc {
        let index = id
            .trim_start_matches(constants::RPC_PREFIX)
            .parse::<u16>()
            .unwrap_or(1);
        let base = 8545 + (index - 1) * 10;
        s.push_str(&format!("    ports:\n      - \"127.0.0.1:{base}:8545\"\n      - \"127.0.0.1:{}:8546\"\n      - \"127.0.0.1:{}:8547\"\n", base+1, base+2));
    }
    Ok(s)
}
fn besu_config(cfg: &NetworkConfig) -> String {
    let mut hosts = vec!["localhost".to_owned(), "127.0.0.1".to_owned()];
    hosts.extend((1..=cfg.validators).map(constants::validator_id));
    hosts.extend((1..=cfg.rpc_nodes).map(constants::rpc_id));
    format!(
        "genesis-file = \"/config/genesis.json\"\nnode-private-key-file = \"/data/key\"\nlogging = \"INFO\"\ndata-path = \"/data\"\np2p-port = {p2p}\nrpc-http-enabled = true\nrpc-http-host = \"0.0.0.0\"\nrpc-http-port = 8545\nrpc-http-api = [\"ETH\", \"NET\", \"QBFT\", \"ADMIN\", \"WEB3\"]\nrpc-http-cors-origins = [\"all\"]\nrpc-ws-enabled = true\nrpc-ws-host = \"0.0.0.0\"\nrpc-ws-port = 8546\nrpc-ws-api = [\"ETH\", \"NET\", \"QBFT\", \"ADMIN\", \"WEB3\"]\ngraphql-http-enabled = true\ngraphql-http-host = \"0.0.0.0\"\ngraphql-http-port = 8547\ngraphql-http-cors-origins = [\"all\"]\nhost-allowlist = [{hosts}]\nstatic-nodes-file = \"/config/static-nodes.json\"\ndiscovery-enabled = true\nmetrics-enabled = true\nmetrics-host = \"0.0.0.0\"\nmetrics-port = 9545\nmetrics-protocol = \"PROMETHEUS\"\n",
        p2p = cfg.p2p_port,
        hosts = hosts
            .iter()
            .map(|h| format!("\"{h}\""))
            .collect::<Vec<_>>()
            .join(", "),
    )
}
fn observer_compose_yaml(cfg: &NetworkConfig) -> String {
    let mut out = String::from("services:\n  collector:\n    profiles: [observer]\n    build:\n      context: ./collector\n      dockerfile: Dockerfile\n    image: besu-observation-collector:0.1.0\n    environment:\n      COLLECTOR_LISTEN_ADDR: 0.0.0.0:9080\n      RUST_LOG: info\n    networks: [besu-observer-network]\n");
    for i in 1..=cfg.validators {
        out.push_str(&observer_node_block(&constants::validator_id(i), &cfg.root));
    }
    for i in 1..=cfg.rpc_nodes {
        out.push_str(&observer_node_block(&constants::rpc_id(i), &cfg.root));
    }
    out.push_str("  visualizer-gateway:\n    networks:\n      test-besu-network: {}\n      besu-observer-network: {}\nnetworks:\n  besu-observer-network:\n    name: besu-observer-network\n    driver: bridge\n");
    out
}
fn observer_node_block(id: &str, root: &Path) -> String {
    let plugin = observer_plugin_filename(root);
    format!("  {id}:
\n    environment:\n      BESU_OBSERVER_NODE: {id}\n      BESU_OBSERVER_COLLECTOR_URL: http://collector:9080/api/v1/observations\n    volumes:\n      - type: bind\n        source: ./besu-observer-plugin/build/libs/{plugin}\n        bind:\n          create_host_path: false\n        target: /opt/besu/plugins/besu-observer-plugin.jar\n        read_only: true\n    depends_on:\n      collector:\n        condition: service_started\n    networks:\n      - test-besu-network\n      - besu-observer-network\n")
}
fn observer_plugin_filename(root: &Path) -> String {
    let libs = root.join("besu-observer-plugin/build/libs");
    fs::read_dir(libs)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".jar") && !n.ends_with("-plain.jar"))
        .min()
        .unwrap_or_else(|| "besu-observer-plugin-0.1.0.jar".into())
}

fn caddyfile(m: &Manifest) -> String {
    let mut s = String::from(":80 {\n  root * /srv\n  @health path /healthz\n  respond @health ok 200\n  handle_path /collector/* {\n    reverse_proxy collector:9080\n  }\n");
    for n in &m.nodes {
        s.push_str(&format!(
            "  handle_path /rpc/{}* {{\n    reverse_proxy {}:8545\n  }}\n  handle_path /ws/{}* {{\n    reverse_proxy {}:8546\n  }}\n",
            n.id, n.id, n.id, n.id
        ));
    }
    s.push_str("  file_server\n}\n");
    s
}

fn prometheus(m: &Manifest) -> String {
    let targets = m
        .nodes
        .iter()
        .map(|n| format!("        - {}:9545", n.id))
        .collect::<Vec<_>>()
        .join("\n");
    format!("global:\n  scrape_interval: 15s\nscrape_configs:\n  - job_name: besu\n    static_configs:\n      - targets:\n{targets}\n")
}

fn grafana_datasource() -> &'static str {
    "apiVersion: 1\ndatasources:\n  - name: Prometheus\n    type: prometheus\n    access: proxy\n    url: http://prometheus:9090\n    isDefault: true\n"
}
fn grafana_dashboard_provider() -> &'static str {
    "apiVersion: 1\nproviders:\n  - name: Besu\n    type: file\n    options:\n      path: /var/lib/grafana/dashboards\n"
}

fn grafana_dashboard() -> &'static str {
    r#"{"dashboard":{"title":"Besu Network","panels":[{"type":"timeseries","title":"Node availability","targets":[{"expr":"up"}]}]},"overwrite":true}"#
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_config(root: &Path) -> NetworkConfig {
        NetworkConfig {
            root: root.to_path_buf(),
            validators: 2,
            rpc_nodes: 2,
            chain_id: 1337,
            p2p_port: 30303,
            subnet: "172.16.239.0/24".into(),
            force: false,
        }
    }

    #[test]
    fn static_nodes_include_validators_and_rpc_nodes() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "besu-net-static-nodes-{}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        let cfg = test_config(&root);
        fs::create_dir_all(cfg.nodes_dir().join(constants::validator_id(1)))?;
        fs::create_dir_all(cfg.nodes_dir().join(constants::validator_id(2)))?;
        fs::create_dir_all(root.join(constants::RUNTIME_DIR))?;
        for (path, key) in [
            (cfg.nodes_dir().join("validator1/key.pub"), "0xvalidator1"),
            (cfg.nodes_dir().join("validator2/key.pub"), "0xvalidator2"),
            (
                root.join(constants::RUNTIME_DIR).join("rpcnode1.pub"),
                "0xrpcnode1",
            ),
            (
                root.join(constants::RUNTIME_DIR).join("rpcnode2.pub"),
                "0xrpcnode2",
            ),
        ] {
            fs::write(path, key)?;
        }

        let output = static_nodes(&cfg)?;
        assert_eq!(output.matches("enode://").count(), 4);
        assert!(output.contains("enode://validator1@validator1:30303"));
        assert!(output.contains("enode://validator2@validator2:30303"));
        assert!(output.contains("enode://rpcnode1@rpcnode1:30303"));
        assert!(output.contains("enode://rpcnode2@rpcnode2:30303"));
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn compose_uses_valid_besu_image_interpolation() -> Result<()> {
        let root = std::env::temp_dir().join("besu-net-compose-test");
        let yaml = compose_yaml(&test_config(&root))?;
        assert!(yaml.contains("image: hyperledger/besu:${BESU_VERSION:-26.7.0}"));
        assert!(!yaml.contains("${{"));
        Ok(())
    }
}
