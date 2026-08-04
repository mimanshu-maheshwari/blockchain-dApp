use crate::config::{load_manifest, Manifest, NetworkConfig, Node};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

pub fn render(cfg: &NetworkConfig, prepare_dirs: bool) -> Result<()> {
    cfg.validate()?;
    let metadata = cfg.root.join(".runtime/besu-net/topology.json");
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
            bail!("existing generated topology differs; run destroy --yes before creating a different network");
        }
        if !cfg.force {
            bail!("generated topology already exists; use --force to re-render or destroy first");
        }
    }
    if prepare_dirs {
        prepare_network(cfg)?;
    }
    let manifest = build_manifest(cfg)?;
    let besu = cfg.config_dir().join("besu");
    fs::write(
        cfg.config_dir().join("network-manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;
    fs::write(cfg.root.join("compose.generated.yaml"), compose_yaml(cfg)?)?;
    fs::write(cfg.root.join("Caddyfile.generated"), caddyfile(&manifest))?;
    fs::write(
        cfg.root.join("prometheus.generated.yml"),
        prometheus(&manifest),
    )?;
    let provisioning = cfg.root.join(".runtime/grafana/provisioning/datasources");
    fs::create_dir_all(&provisioning)?;
    fs::write(provisioning.join("prometheus.yml"), grafana_datasource())?;
    let dashboards = cfg.root.join(".runtime/grafana/provisioning/dashboards");
    fs::create_dir_all(&dashboards)?;
    fs::create_dir_all(cfg.root.join(".runtime/grafana/dashboards"))?;
    fs::write(dashboards.join("default.yml"), grafana_dashboard_provider())?;
    fs::write(
        cfg.root.join(".runtime/grafana/dashboards/besu.json"),
        grafana_dashboard(),
    )?;
    fs::write(
        cfg.root.join("compose.observer.generated.yaml"),
        observer_compose_yaml(cfg),
    )?;
    fs::write(besu.join("static-nodes.json"), static_nodes(cfg))?;
    fs::write(besu.join("config.generated.toml"), besu_config(cfg))?;
    let runtime = cfg.root.join(".runtime/besu-net");
    fs::create_dir_all(&runtime)?;
    fs::write(
        runtime.join("topology.json"),
        serde_json::to_string_pretty(&requested)?,
    )?;
    if !besu.join(".env").exists() {
        fs::write(besu.join(".env"), "# Generated runtime environment\n")?;
    }
    println!(
        "Generated {} validators and {} RPC nodes",
        cfg.validators, cfg.rpc_nodes
    );
    Ok(())
}

fn prepare_network(cfg: &NetworkConfig) -> Result<()> {
    let besu = cfg.config_dir().join("besu");
    let network_files = besu.join("networkFiles");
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
    let runtime = cfg.root.join(".runtime/besu-net");
    fs::create_dir_all(&runtime)?;
    let qbft = runtime.join("qbftConfig.generated.json");
    fs::write(&qbft, serde_json::to_vec_pretty(&value)?)?;
    run(
        &cfg.besu_bin(),
        &[
            "operator",
            "generate-blockchain-config",
            "--config-file",
            qbft.to_str().unwrap(),
            "--to",
            network_files.to_str().unwrap(),
            "--private-key-file-name",
            "key",
        ],
    )?;
    fs::copy(
        network_files.join("genesis.json"),
        besu.join("genesis.json"),
    )?;
    let mut key_dirs = fs::read_dir(network_files.join("keys"))?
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
        let dest = cfg.nodes_dir().join(format!("validator{}", index + 1));
        fs::create_dir_all(&dest)?;
        fs::copy(source.join("key"), dest.join("key"))?;
        fs::copy(source.join("key.pub"), dest.join("key.pub"))?;
    }
    for index in 1..=cfg.rpc_nodes {
        let dest = cfg.nodes_dir().join(format!("rpcnode{index}"));
        fs::create_dir_all(&dest)?;
        fs::write(
            dest.join("key"),
            command_output("openssl", &["rand", "-hex", "32"])?,
        )?;
    }
    Ok(())
}

fn build_manifest(cfg: &NetworkConfig) -> Result<Manifest> {
    let mut nodes = Vec::new();
    let runtime = cfg.root.join(".runtime/besu-net");
    for index in 1..=cfg.validators {
        let id = format!("validator{index}");
        let dir = cfg.nodes_dir().join(&id);
        let address_file = runtime.join(format!("{id}.address"));
        run(
            &cfg.besu_bin(),
            &[
                "public-key",
                "export-address",
                "--node-private-key-file",
                dir.join("key").to_str().unwrap(),
                "--to",
                address_file.to_str().unwrap(),
            ],
        )?;
        let address = fs::read_to_string(address_file)?;
        let enode = fs::read_to_string(dir.join("key.pub"))?
            .trim()
            .trim_start_matches("0x")
            .to_owned();
        nodes.push(Node {
            id: id.clone(),
            display_name: id.clone(),
            role: "validator".into(),
            validator_address: Some(address.trim().into()),
            enode_id: Some(format!("0x{enode}")),
            rpc_url: format!("/rpc/{id}"),
            ws_url: format!("/ws/{id}"),
        });
    }
    for index in 1..=cfg.rpc_nodes {
        let id = format!("rpcnode{index}");
        let dir = cfg.nodes_dir().join(&id);
        let public_file = runtime.join(format!("{id}.pub"));
        run(
            &cfg.besu_bin(),
            &[
                "public-key",
                "export",
                "--node-private-key-file",
                dir.join("key").to_str().unwrap(),
                "--to",
                public_file.to_str().unwrap(),
            ],
        )?;
        let enode = fs::read_to_string(public_file)?
            .trim()
            .trim_start_matches("0x")
            .to_owned();
        nodes.push(Node {
            id: id.clone(),
            display_name: id.clone(),
            role: "rpc".into(),
            validator_address: None,
            enode_id: Some(format!("0x{enode}")),
            rpc_url: format!("/rpc/{id}"),
            ws_url: format!("/ws/{id}"),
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
    if !root.join("compose.generated.yaml").exists() {
        bail!("missing generated Compose file");
    }
    println!("OK: chain {} with {} nodes", m.chain_id, m.nodes.len());
    Ok(())
}
fn static_nodes(cfg: &NetworkConfig) -> String {
    let entries = (1..=cfg.validators)
        .map(|i| {
            let key = fs::read_to_string(cfg.nodes_dir().join(format!("validator{i}/key.pub")))
                .unwrap_or_default();
            format!(
                "  \"enode://{}@validator{}:{}\"",
                key.trim().trim_start_matches("0x"),
                i,
                cfg.p2p_port
            )
        })
        .collect::<Vec<_>>();
    format!("[\n{}\n]\n", entries.join(",\n"))
}
fn compose_yaml(cfg: &NetworkConfig) -> Result<String> {
    let subnet = cfg.subnet.clone();
    let mut out = format!("x-besu-def: &besu-def\n  restart: on-failure\n  image: hyperledger/besu:${{BESU_VERSION:-26.7.0}}\n  env_file: [./config/besu/.env]\n  entrypoint:\n    - /bin/bash\n    - -c\n    - |\n      /opt/besu/bin/besu --config-file=/config/config.toml --Xdns-enabled=true --p2p-host=$$BESU_P2P_HOST --nat-method=DOCKER --profile=ENTERPRISE\n\nservices:\n");
    for i in 1..=cfg.validators {
        out.push_str(&service_block(
            cfg,
            &format!("validator{i}"),
            i + 10,
            false,
        )?);
    }
    for i in 1..=cfg.rpc_nodes {
        out.push_str(&service_block(
            cfg,
            &format!("rpcnode{i}"),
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
        let index = id.trim_start_matches("rpcnode").parse::<u16>().unwrap_or(1);
        let base = 8545 + (index - 1) * 10;
        s.push_str(&format!("    ports:\n      - \"127.0.0.1:{base}:8545\"\n      - \"127.0.0.1:{}:8546\"\n      - \"127.0.0.1:{}:8547\"\n", base+1, base+2));
    }
    Ok(s)
}
fn besu_config(cfg: &NetworkConfig) -> String {
    let mut hosts = vec!["localhost".to_owned(), "127.0.0.1".to_owned()];
    hosts.extend((1..=cfg.validators).map(|i| format!("validator{i}")));
    hosts.extend((1..=cfg.rpc_nodes).map(|i| format!("rpcnode{i}")));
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
        out.push_str(&observer_node_block(&format!("validator{i}"), &cfg.root));
    }
    for i in 1..=cfg.rpc_nodes {
        out.push_str(&observer_node_block(&format!("rpcnode{i}"), &cfg.root));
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
