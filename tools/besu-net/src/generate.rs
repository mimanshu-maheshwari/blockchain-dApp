//! Renders every generated artifact from a [`NetworkConfig`].
//!
//! Nothing here embeds a version, port, image name or network name directly:
//! all of them arrive through [`crate::settings::Settings`], so `besu-net.toml`
//! stays the single place they are declared.

use crate::compose::{
    BindMount, Build, ComposeFile, DependsOn, Ipam, IpamConfig, Network, NetworkAttachment, Service,
    ServiceNetworks, Volume,
};
use crate::config::{load_manifest, Manifest, NetworkConfig, Node};
use crate::constants;
use crate::docker;
use crate::settings::Settings;
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub fn render(cfg: &NetworkConfig, prepare_dirs: bool) -> Result<()> {
    cfg.validate()?;
    let runtime = cfg.root.join(constants::RUNTIME_DIR);
    let metadata = runtime.join(constants::TOPOLOGY_FILE);
    let requested = topology_record(cfg);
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
    let besu_dir = cfg.config_dir().join(constants::BESU_CONFIG_DIR);

    fs::write(
        cfg.root.join(constants::MANIFEST_FILE),
        serde_json::to_string_pretty(&manifest)?,
    )?;
    fs::write(cfg.root.join(constants::COMPOSE_FILE), compose_yaml(cfg)?)?;
    fs::write(
        cfg.root.join(constants::OBSERVER_COMPOSE_FILE),
        observer_compose_yaml(cfg)?,
    )?;
    fs::write(
        cfg.root.join(constants::CADDYFILE),
        caddyfile(&cfg.settings, &manifest),
    )?;
    fs::write(
        cfg.root.join(constants::PROMETHEUS_CONFIG),
        prometheus(&cfg.settings, &manifest),
    )?;
    fs::write(
        besu_dir.join(constants::STATIC_NODES_BASENAME),
        static_nodes(cfg)?,
    )?;
    fs::write(
        besu_dir.join(constants::GENERATED_CONFIG_BASENAME),
        besu_config(cfg),
    )?;
    write_grafana_provisioning(cfg)?;

    // Root .env is what `docker compose` interpolates from, and what tooling
    // that cannot read TOML (Gradle, Hardhat) reads.
    fs::write(
        cfg.root.join(constants::ENV_FILE),
        cfg.settings.env_file(),
    )?;
    // Per-node runtime environment, referenced by every Besu service.
    if !besu_dir.join(constants::ENV_FILE).exists() {
        fs::write(
            besu_dir.join(constants::ENV_FILE),
            "# Generated runtime environment\n",
        )?;
    }

    fs::create_dir_all(&runtime)?;
    fs::write(metadata, serde_json::to_string_pretty(&requested)?)?;

    println!(
        "Generated {} validators and {} RPC nodes on Besu {}",
        cfg.validators, cfg.rpc_nodes, cfg.settings.versions.besu
    );
    Ok(())
}

/// The subset of configuration that must not change without a destroy, because
/// it is baked into container-owned chain data or the Docker network.
///
/// Deliberately excludes the Besu version and image names: those are container
/// concerns that a `down`/`up` picks up, so bumping a version in
/// `besu-net.toml` must not force a chain wipe.
fn topology_record(cfg: &NetworkConfig) -> Value {
    serde_json::json!({
        "validators": cfg.validators,
        "rpc_nodes": cfg.rpc_nodes,
        "chain_id": cfg.chain_id,
        "p2p_port": cfg.p2p_port,
        "subnet": cfg.subnet,
    })
}

fn prepare_network(cfg: &NetworkConfig) -> Result<()> {
    let besu_dir = cfg.config_dir().join(constants::BESU_CONFIG_DIR);
    let network_files = besu_dir.join(constants::NETWORK_FILES_DIR);
    if network_files.exists() {
        fs::remove_dir_all(&network_files)?;
    }
    if cfg.nodes_dir().exists() {
        let has_existing = fs::read_dir(cfg.nodes_dir())?.next().is_some();
        if has_existing && !cfg.force {
            bail!("generated node data already exists; use --force or destroy first");
        }
        docker::remove_dir_all(&cfg.settings, &cfg.nodes_dir())?;
    }
    fs::create_dir_all(&network_files)?;
    fs::create_dir_all(cfg.nodes_dir())?;

    // Feed the requested topology into Besu's QBFT operator config.
    let mut value: Value = serde_json::from_str(&fs::read_to_string(
        besu_dir.join(constants::QBFT_CONFIG_FILE),
    )?)?;
    value["genesis"]["config"]["chainId"] = Value::from(cfg.chain_id);
    value["blockchain"]["nodes"]["count"] = Value::from(cfg.validators);
    let runtime = cfg.root.join(constants::RUNTIME_DIR);
    fs::create_dir_all(&runtime)?;
    let qbft = runtime.join(constants::QBFT_GENERATED_FILE);
    fs::write(&qbft, serde_json::to_vec_pretty(&value)?)?;

    docker::besu(
        &cfg.settings,
        &cfg.root,
        &[
            constants::BESU_OPERATOR_COMMAND.into(),
            constants::BESU_GENERATE_CONFIG.into(),
            constants::CONFIG_FILE_FLAG.into(),
            docker::container_path(&cfg.root, &qbft)?,
            constants::TO_FLAG.into(),
            docker::container_path(&cfg.root, &network_files)?,
            constants::PRIVATE_KEY_FILE_NAME_FLAG.into(),
            constants::KEY_FILE.into(),
        ],
    )?;

    fs::copy(
        network_files.join(constants::GENESIS_FILE),
        besu_dir.join(constants::GENESIS_FILE),
    )?;

    let mut key_dirs = fs::read_dir(network_files.join(constants::KEYS_DIR))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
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
        let dest = cfg.nodes_dir().join(cfg.validator_id(u16::try_from(index + 1)?));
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

    // RPC nodes are not validators, so their keys are plain 32-byte secrets
    // generated in-process rather than through an external tool.
    for index in 1..=cfg.rpc_nodes {
        let dest = cfg.nodes_dir().join(cfg.rpc_id(index));
        fs::create_dir_all(&dest)?;
        fs::write(dest.join(constants::KEY_FILE), random_private_key()?)?;
    }
    Ok(())
}

/// A hex-encoded 256-bit secret from the operating system CSPRNG.
fn random_private_key() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).context("read operating system entropy")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn build_manifest(cfg: &NetworkConfig) -> Result<Manifest> {
    let mut nodes = Vec::with_capacity((cfg.validators + cfg.rpc_nodes) as usize);
    let runtime = cfg.root.join(constants::RUNTIME_DIR);
    fs::create_dir_all(&runtime)?;

    for index in 1..=cfg.validators {
        let id = cfg.validator_id(index);
        let key = cfg.nodes_dir().join(&id).join(constants::KEY_FILE);
        let address_file = runtime.join(format!("{id}.address"));
        besu_key_command(cfg, constants::BESU_EXPORT_ADDRESS, &key, &address_file)?;
        nodes.push(Node {
            role: constants::VALIDATOR_ROLE.into(),
            validator_address: Some(fs::read_to_string(&address_file)?.trim().to_owned()),
            enode_id: Some(read_enode(&cfg.nodes_dir().join(&id).join(constants::PUBLIC_KEY_FILE))?),
            rpc_url: format!("{}{id}", constants::RPC_PATH_PREFIX),
            ws_url: format!("{}{id}", constants::WS_PATH_PREFIX),
            display_name: id.clone(),
            id,
        });
    }

    for index in 1..=cfg.rpc_nodes {
        let id = cfg.rpc_id(index);
        let key = cfg.nodes_dir().join(&id).join(constants::KEY_FILE);
        let public_file = runtime.join(format!("{id}.pub"));
        besu_key_command(cfg, constants::BESU_EXPORT, &key, &public_file)?;
        nodes.push(Node {
            role: constants::RPC_ROLE.into(),
            validator_address: None,
            enode_id: Some(read_enode(&public_file)?),
            rpc_url: format!("{}{id}", constants::RPC_PATH_PREFIX),
            ws_url: format!("{}{id}", constants::WS_PATH_PREFIX),
            display_name: id.clone(),
            id,
        });
    }

    Ok(Manifest {
        schema_version: cfg.settings.schema.manifest,
        chain_id: cfg.chain_id,
        nodes,
    })
}

/// Run `besu public-key <subcommand>` against a node key inside the Besu image.
///
/// The result is a pure function of the key, so an existing output that is
/// newer than the key is reused. That keeps `render` offline and fast, and
/// means re-rendering after a version bump does not require pulling the new
/// image before the node keys have changed.
fn besu_key_command(
    cfg: &NetworkConfig,
    subcommand: &str,
    key: &Path,
    destination: &Path,
) -> Result<()> {
    if is_newer_than(destination, key) {
        return Ok(());
    }
    docker::besu(
        &cfg.settings,
        &cfg.root,
        &[
            constants::BESU_PUBLIC_KEY_COMMAND.into(),
            subcommand.into(),
            constants::NODE_PRIVATE_KEY_FLAG.into(),
            docker::container_path(&cfg.root, key)?,
            constants::TO_FLAG.into(),
            docker::container_path(&cfg.root, destination)?,
        ],
    )
}

/// True when `artifact` exists and is at least as new as `source`.
fn is_newer_than(artifact: &Path, source: &Path) -> bool {
    let Ok(built) = artifact.metadata().and_then(|m| m.modified()) else {
        return false;
    };
    match source.metadata().and_then(|m| m.modified()) {
        Ok(source_time) => built >= source_time,
        Err(_) => false,
    }
}

fn read_enode(path: &Path) -> Result<String> {
    let raw = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    Ok(format!(
        "{}{}",
        constants::HEX_PREFIX,
        raw.trim().trim_start_matches(constants::HEX_PREFIX)
    ))
}

pub fn read_manifest(root: &Path) -> Result<Manifest> {
    load_manifest(root)
}

/// Validate the generated state, including agreement between `besu-net.toml`
/// and the values other build systems carry.
pub fn check(root: &Path, settings: &Settings) -> Result<()> {
    let manifest = load_manifest(root)?;
    if manifest.nodes.is_empty() {
        bail!("manifest has no nodes");
    }
    if !root.join(constants::COMPOSE_FILE).exists() {
        bail!("missing generated Compose file");
    }
    if manifest.schema_version != settings.schema.manifest {
        bail!(
            "manifest schema_version {} does not match [schema].manifest {} in {}",
            manifest.schema_version,
            settings.schema.manifest,
            crate::settings::SETTINGS_FILE
        );
    }
    check_plugin_properties(root, settings)?;
    println!(
        "OK: chain {} with {} nodes on Besu {}",
        manifest.chain_id,
        manifest.nodes.len(),
        settings.versions.besu
    );
    Ok(())
}

/// The plugin's `gradle.properties` exists so a standalone `./gradlew jar`
/// works; this catches it drifting from `besu-net.toml`.
fn check_plugin_properties(root: &Path, settings: &Settings) -> Result<()> {
    let path = root.join(constants::PLUGIN_PROPERTIES_FILE);
    let Ok(contents) = fs::read_to_string(&path) else {
        return Ok(());
    };
    for (key, expected) in [
        ("besuVersion", &settings.versions.besu),
        ("pluginVersion", &settings.versions.plugin),
    ] {
        let found = contents.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name.trim() == key).then(|| value.trim().to_owned())
        });
        if let Some(found) = found {
            if &found != expected {
                bail!(
                    "{} declares {key}={found}, but {} declares {expected}",
                    path.display(),
                    crate::settings::SETTINGS_FILE
                );
            }
        }
    }
    Ok(())
}

// -- Besu peering -------------------------------------------------------------

fn static_nodes(cfg: &NetworkConfig) -> Result<String> {
    let runtime = cfg.root.join(constants::RUNTIME_DIR);
    let mut entries = Vec::with_capacity((cfg.validators + cfg.rpc_nodes) as usize);
    for index in 1..=cfg.validators {
        let id = cfg.validator_id(index);
        let key_path = cfg.nodes_dir().join(&id).join(constants::PUBLIC_KEY_FILE);
        entries.push(enode_entry(&id, &key_path, cfg.p2p_port)?);
    }
    for index in 1..=cfg.rpc_nodes {
        let id = cfg.rpc_id(index);
        let key_path = runtime.join(format!("{id}.pub"));
        entries.push(enode_entry(&id, &key_path, cfg.p2p_port)?);
    }
    Ok(format!("[\n{}\n]\n", entries.join(",\n")))
}

fn enode_entry(id: &str, key_path: &Path, p2p_port: u16) -> Result<String> {
    let key = fs::read_to_string(key_path)
        .with_context(|| format!("read public key for {id} from {}", key_path.display()))?;
    Ok(format!(
        "  \"enode://{}@{id}:{p2p_port}\"",
        key.trim().trim_start_matches(constants::HEX_PREFIX)
    ))
}

// -- Compose ------------------------------------------------------------------

/// Fields every Besu service shares. Previously a YAML anchor; Serde cannot
/// emit anchors, so it is applied per service instead.
fn besu_service_base(cfg: &NetworkConfig, id: &str) -> Service {
    let besu_config_dir = format!("./{}/{}", constants::CONFIG_DIR, constants::BESU_CONFIG_DIR);
    Service {
        // The resolved version is baked in as the default so the file stands
        // alone, while BESU_VERSION from the generated .env can still override
        // it for an ad-hoc `docker compose` run.
        image: Some(format!(
            "{repo}:${{BESU_VERSION:-{version}}}",
            repo = cfg.settings.images.besu,
            version = cfg.settings.versions.besu,
        )),
        container_name: Some(id.to_owned()),
        restart: Some("on-failure".into()),
        env_file: Some(vec![format!(
            "{besu_config_dir}/{}",
            constants::ENV_FILE
        )]),
        entrypoint: Some(vec![
            constants::CONTAINER_SHELL.into(),
            "-c".into(),
            besu_entrypoint_command(),
        ]),
        volumes: Some(vec![
            Volume::read_only(
                &format!("{besu_config_dir}/{}", constants::GENERATED_CONFIG_BASENAME),
                constants::CONTAINER_CONFIG_TOML,
            ),
            Volume::read_only(
                &format!("{besu_config_dir}/{}", constants::GENESIS_FILE),
                constants::CONTAINER_GENESIS,
            ),
            Volume::read_only(
                &format!("{besu_config_dir}/{}", constants::STATIC_NODES_BASENAME),
                constants::CONTAINER_STATIC_NODES,
            ),
            Volume::writable(
                &format!("./{}/{id}", constants::NODES_DIR),
                constants::CONTAINER_DATA_DIR,
            ),
        ]),
        ..Default::default()
    }
}

/// The command each Besu container runs. `$$` escapes Compose interpolation so
/// the shell expands `BESU_P2P_HOST` at container start.
fn besu_entrypoint_command() -> String {
    format!(
        "{besu} {config}={config_path} --Xdns-enabled=true --p2p-host=$$BESU_P2P_HOST \
         --nat-method=DOCKER --profile=ENTERPRISE",
        besu = constants::BESU_ENTRYPOINT,
        config = constants::CONFIG_FILE_FLAG,
        config_path = constants::CONTAINER_CONFIG_TOML,
    )
}

fn compose_yaml(cfg: &NetworkConfig) -> Result<String> {
    let settings = &cfg.settings;
    let network = settings.networks.besu.clone();
    let mut services = Vec::new();

    for (position, id) in cfg.node_ids().iter().enumerate() {
        let ordinal = cfg.node_ordinal(u16::try_from(position + 1)?);
        let ip = cfg.node_ip(ordinal)?.to_string();
        let mut service = besu_service_base(cfg, id);
        service.environment = Some(BTreeMap::from([
            ("SERVICE_NAME".to_owned(), id.clone()),
            ("BESU_P2P_HOST".to_owned(), ip.clone()),
        ]));
        service.networks = Some(ServiceNetworks::Detailed(vec![(
            network.clone(),
            NetworkAttachment {
                ipv4_address: Some(ip),
            },
        )]));
        // Only RPC nodes publish host ports; validators stay internal.
        if position >= cfg.validators as usize {
            let index = u16::try_from(position + 1)? - cfg.validators;
            let base = settings.rpc_host_port(index);
            service.ports = Some(vec![
                format!("127.0.0.1:{base}:{}", settings.ports.rpc_http),
                format!("127.0.0.1:{}:{}", base + 1, settings.ports.rpc_ws),
                format!("127.0.0.1:{}:{}", base + 2, settings.ports.graphql),
            ]);
        }
        services.push((id.clone(), service));
    }

    services.push((
        "prometheus".into(),
        Service {
            image: Some(settings.images.prometheus.clone()),
            ports: Some(vec![format!(
                "127.0.0.1:{p}:{p}",
                p = settings.ports.prometheus
            )]),
            volumes: Some(vec![Volume::read_only(
                &format!("./{}", constants::PROMETHEUS_CONFIG),
                constants::PROMETHEUS_CONFIG_TARGET,
            )]),
            networks: Some(ServiceNetworks::List(vec![network.clone()])),
            ..Default::default()
        },
    ));
    services.push((
        "grafana".into(),
        Service {
            image: Some(settings.images.grafana.clone()),
            user: Some(constants::ROOT_USER.into()),
            ports: Some(vec![format!(
                "127.0.0.1:{p}:{p}",
                p = settings.ports.grafana
            )]),
            volumes: Some(vec![
                Volume::writable(
                    &format!("./{}", constants::GRAFANA_RUNTIME_DIR),
                    constants::GRAFANA_DATA_DIR,
                ),
                Volume::read_only(
                    &format!("./{}/provisioning", constants::GRAFANA_RUNTIME_DIR),
                    constants::GRAFANA_PROVISIONING_DIR,
                ),
            ]),
            networks: Some(ServiceNetworks::List(vec![network.clone()])),
            ..Default::default()
        },
    ));
    services.push((
        "visualizer-gateway".into(),
        Service {
            image: Some(settings.images.caddy.clone()),
            ports: Some(vec![format!("127.0.0.1:{}:80", settings.ports.gateway)]),
            volumes: Some(vec![
                Volume::read_only(
                    &format!("./{}", constants::VISUALIZER_DIST_DIR),
                    constants::CADDY_SITE_ROOT,
                ),
                Volume::read_only(
                    &format!("./{}", constants::MANIFEST_FILE),
                    constants::CADDY_MANIFEST_TARGET,
                ),
                Volume::read_only(
                    &format!("./{}", constants::CADDYFILE),
                    constants::CADDYFILE_TARGET,
                ),
            ]),
            networks: Some(ServiceNetworks::List(vec![network.clone()])),
            ..Default::default()
        },
    ));

    ComposeFile {
        services,
        networks: vec![(
            network.clone(),
            Network {
                name: Some(network),
                driver: Some("bridge".into()),
                ipam: Some(Ipam {
                    config: vec![IpamConfig {
                        subnet: cfg.subnet.clone(),
                    }],
                }),
            },
        )],
    }
    .to_yaml()
}

fn observer_compose_yaml(cfg: &NetworkConfig) -> Result<String> {
    let settings = &cfg.settings;
    let observer_network = settings.networks.observer.clone();
    let besu_network = settings.networks.besu.clone();
    let plugin_source = observer_plugin_source(&cfg.root, settings);
    let collector_url = format!(
        "http://collector:{}{}",
        settings.ports.collector,
        constants::COLLECTOR_OBSERVATIONS_PATH
    );

    let mut services = vec![(
        "collector".to_owned(),
        Service {
            profiles: Some(vec![constants::OBSERVER_PROFILE.into()]),
            build: Some(Build {
                // Built from the repository root so the workspace manifest and
                // lockfile are inside the build context.
                context: ".".into(),
                dockerfile: format!("./{}/Dockerfile", constants::COLLECTOR_DIR),
            }),
            image: Some(settings.collector_image()),
            environment: Some(BTreeMap::from([
                (
                    "COLLECTOR_LISTEN_ADDR".to_owned(),
                    format!("0.0.0.0:{}", settings.ports.collector),
                ),
                ("RUST_LOG".to_owned(), "info".to_owned()),
            ])),
            networks: Some(ServiceNetworks::List(vec![observer_network.clone()])),
            ..Default::default()
        },
    )];

    for id in cfg.node_ids() {
        services.push((
            id.clone(),
            Service {
                environment: Some(BTreeMap::from([
                    ("BESU_OBSERVER_NODE".to_owned(), id.clone()),
                    (
                        "BESU_OBSERVER_COLLECTOR_URL".to_owned(),
                        collector_url.clone(),
                    ),
                ])),
                volumes: Some(vec![Volume::Bind(BindMount::existing_file(
                    plugin_source.clone(),
                    constants::CONTAINER_PLUGIN_JAR,
                ))]),
                depends_on: Some(BTreeMap::from([(
                    "collector".to_owned(),
                    DependsOn {
                        condition: "service_started".into(),
                    },
                )])),
                networks: Some(ServiceNetworks::List(vec![
                    besu_network.clone(),
                    observer_network.clone(),
                ])),
                ..Default::default()
            },
        ));
    }

    // The gateway must reach the collector as well as the Besu nodes.
    services.push((
        "visualizer-gateway".to_owned(),
        Service {
            networks: Some(ServiceNetworks::Detailed(vec![
                (besu_network, NetworkAttachment::default()),
                (observer_network.clone(), NetworkAttachment::default()),
            ])),
            ..Default::default()
        },
    ));

    ComposeFile {
        services,
        networks: vec![(
            observer_network.clone(),
            Network {
                name: Some(observer_network),
                driver: Some("bridge".into()),
                ipam: None,
            },
        )],
    }
    .to_yaml()
}

/// Compose-relative path to the observer plugin JAR, resolved before
/// serialization so no post-hoc text surgery on the generated file is needed.
fn observer_plugin_source(root: &Path, settings: &Settings) -> String {
    let name = docker::find_plugin_jar(root)
        .and_then(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| format!("besu-observer-plugin-{}.jar", settings.versions.plugin));
    format!("./{}/{name}", constants::PLUGIN_LIBS_DIR)
}

// -- Besu node configuration --------------------------------------------------

fn besu_config(cfg: &NetworkConfig) -> String {
    let settings = &cfg.settings;
    let mut hosts = vec!["localhost".to_owned(), "127.0.0.1".to_owned()];
    hosts.extend(cfg.node_ids());
    let allowlist = hosts
        .iter()
        .map(|host| format!("\"{host}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let apis = "[\"ETH\", \"NET\", \"QBFT\", \"ADMIN\", \"WEB3\"]";
    format!(
        "genesis-file = \"{genesis}\"\n\
         node-private-key-file = \"{key}\"\n\
         logging = \"INFO\"\n\
         data-path = \"{data}\"\n\
         p2p-port = {p2p}\n\
         rpc-http-enabled = true\n\
         rpc-http-host = \"0.0.0.0\"\n\
         rpc-http-port = {http}\n\
         rpc-http-api = {apis}\n\
         rpc-http-cors-origins = [\"all\"]\n\
         rpc-ws-enabled = true\n\
         rpc-ws-host = \"0.0.0.0\"\n\
         rpc-ws-port = {ws}\n\
         rpc-ws-api = {apis}\n\
         graphql-http-enabled = true\n\
         graphql-http-host = \"0.0.0.0\"\n\
         graphql-http-port = {graphql}\n\
         graphql-http-cors-origins = [\"all\"]\n\
         host-allowlist = [{allowlist}]\n\
         static-nodes-file = \"{static_nodes}\"\n\
         discovery-enabled = true\n\
         metrics-enabled = true\n\
         metrics-host = \"0.0.0.0\"\n\
         metrics-port = {metrics}\n\
         metrics-protocol = \"PROMETHEUS\"\n",
        genesis = constants::CONTAINER_GENESIS,
        key = constants::CONTAINER_KEY_FILE,
        data = constants::CONTAINER_DATA_DIR,
        p2p = cfg.p2p_port,
        http = settings.ports.rpc_http,
        ws = settings.ports.rpc_ws,
        graphql = settings.ports.graphql,
        metrics = settings.ports.metrics,
        static_nodes = constants::CONTAINER_STATIC_NODES,
    )
}

// -- Gateway and monitoring ---------------------------------------------------

fn caddyfile(settings: &Settings, manifest: &Manifest) -> String {
    let mut out = format!(
        ":80 {{\n  root * {root}\n  @health path /healthz\n  respond @health ok 200\n  \
         handle {manifest_route} {{\n    root * {manifest_dir}\n    file_server\n  }}\n  \
         handle_path {collector}* {{\n    reverse_proxy collector:{collector_port}\n  }}\n",
        root = constants::CADDY_SITE_ROOT,
        manifest_route = constants::MANIFEST_ROUTE,
        manifest_dir = constants::CADDY_MANIFEST_DIR,
        collector = constants::COLLECTOR_PATH_PREFIX,
        collector_port = settings.ports.collector,
    );
    for node in &manifest.nodes {
        out.push_str(&format!(
            "  handle_path {rpc}{id}* {{\n    reverse_proxy {id}:{http}\n  }}\n  \
             handle_path {ws}{id}* {{\n    reverse_proxy {id}:{ws_port}\n  }}\n",
            rpc = constants::RPC_PATH_PREFIX,
            ws = constants::WS_PATH_PREFIX,
            id = node.id,
            http = settings.ports.rpc_http,
            ws_port = settings.ports.rpc_ws,
        ));
    }
    out.push_str("  file_server\n}\n");
    out
}

fn prometheus(settings: &Settings, manifest: &Manifest) -> String {
    let targets = manifest
        .nodes
        .iter()
        .map(|node| format!("        - {}:{}", node.id, settings.ports.metrics))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "global:\n  scrape_interval: 15s\nscrape_configs:\n  - job_name: besu\n    \
         static_configs:\n      - targets:\n{targets}\n"
    )
}

fn write_grafana_provisioning(cfg: &NetworkConfig) -> Result<()> {
    let grafana = cfg.root.join(constants::GRAFANA_RUNTIME_DIR);
    let datasources = grafana.join("provisioning/datasources");
    let dashboards = grafana.join("provisioning/dashboards");
    fs::create_dir_all(&datasources)?;
    fs::create_dir_all(&dashboards)?;
    fs::create_dir_all(grafana.join("dashboards"))?;
    fs::write(
        datasources.join("prometheus.yml"),
        format!(
            "apiVersion: 1\ndatasources:\n  - name: Prometheus\n    type: prometheus\n    \
             access: proxy\n    url: http://prometheus:{}\n    isDefault: true\n",
            cfg.settings.ports.prometheus
        ),
    )?;
    fs::write(
        dashboards.join("default.yml"),
        format!(
            "apiVersion: 1\nproviders:\n  - name: Besu\n    type: file\n    options:\n      \
             path: {}\n",
            constants::GRAFANA_DASHBOARD_DIR
        ),
    )?;
    fs::write(
        grafana.join("dashboards/besu.json"),
        r#"{"dashboard":{"title":"Besu Network","panels":[{"type":"timeseries","title":"Node availability","targets":[{"expr":"up"}]}]},"overwrite":true}"#,
    )?;
    Ok(())
}

/// Paths removed by `destroy`, relative to the project root.
pub fn generated_files() -> [&'static str; 8] {
    [
        constants::COMPOSE_FILE,
        constants::OBSERVER_COMPOSE_FILE,
        constants::CADDYFILE,
        constants::PROMETHEUS_CONFIG,
        constants::MANIFEST_FILE,
        constants::STATIC_NODES_FILE,
        constants::GENERATED_CONFIG_FILE,
        constants::ENV_FILE,
    ]
}

/// Directory holding the generated Grafana runtime state.
pub fn grafana_runtime_dir(root: &Path) -> PathBuf {
    root.join(constants::GRAFANA_RUNTIME_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config(root: &Path) -> NetworkConfig {
        let settings = Settings::default();
        NetworkConfig {
            root: root.to_path_buf(),
            validators: 2,
            rpc_nodes: 2,
            chain_id: settings.topology.chain_id,
            p2p_port: settings.topology.p2p_port,
            subnet: settings.topology.subnet.clone(),
            force: false,
            settings,
        }
    }

    #[test]
    fn static_nodes_include_validators_and_rpc_nodes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cfg = test_config(dir.path());
        fs::create_dir_all(cfg.nodes_dir().join(cfg.validator_id(1)))?;
        fs::create_dir_all(cfg.nodes_dir().join(cfg.validator_id(2)))?;
        fs::create_dir_all(dir.path().join(constants::RUNTIME_DIR))?;
        for (path, key) in [
            (cfg.nodes_dir().join("validator1/key.pub"), "0xvalidator1"),
            (cfg.nodes_dir().join("validator2/key.pub"), "0xvalidator2"),
            (
                dir.path().join(constants::RUNTIME_DIR).join("rpcnode1.pub"),
                "0xrpcnode1",
            ),
            (
                dir.path().join(constants::RUNTIME_DIR).join("rpcnode2.pub"),
                "0xrpcnode2",
            ),
        ] {
            fs::write(path, key)?;
        }

        let output = static_nodes(&cfg)?;
        assert_eq!(output.matches("enode://").count(), 4);
        assert!(output.contains("enode://validator1@validator1:30303"));
        assert!(output.contains("enode://rpcnode2@rpcnode2:30303"));
        Ok(())
    }

    /// The generated file must be valid YAML — the string-concatenation
    /// generator this replaced could not guarantee that.
    #[test]
    fn compose_is_parseable_yaml() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let yaml = compose_yaml(&test_config(dir.path()))?;
        let parsed: serde_yaml::Value = serde_yaml::from_str(&yaml)?;
        assert!(parsed.get("services").is_some(), "{yaml}");
        assert!(!yaml.contains("${{"), "no doubled interpolation:\n{yaml}");
        Ok(())
    }

    #[test]
    fn observer_compose_is_parseable_yaml() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let yaml = observer_compose_yaml(&test_config(dir.path()))?;
        let parsed: serde_yaml::Value = serde_yaml::from_str(&yaml)?;
        assert!(parsed.get("services").is_some(), "{yaml}");
        Ok(())
    }

    #[test]
    fn compose_uses_the_configured_besu_version() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut cfg = test_config(dir.path());
        cfg.settings.versions.besu = "99.9.9".into();
        let yaml = compose_yaml(&cfg)?;
        assert!(yaml.contains("99.9.9"), "{yaml}");
        assert!(!yaml.contains("26.7.0"), "{yaml}");
        Ok(())
    }

    #[test]
    fn rpc_nodes_publish_ports_by_base_and_stride() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cfg = test_config(dir.path());
        let yaml = compose_yaml(&cfg)?;
        assert!(yaml.contains("127.0.0.1:8545:8545"), "{yaml}");
        assert!(yaml.contains("127.0.0.1:8555:8545"), "{yaml}");
        Ok(())
    }

    /// Validators must not publish host ports; only RPC nodes do.
    #[test]
    fn validators_do_not_publish_host_ports() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cfg = test_config(dir.path());
        let yaml = compose_yaml(&cfg)?;
        let parsed: serde_yaml::Value = serde_yaml::from_str(&yaml)?;
        let services = parsed.get("services").unwrap();
        assert!(services.get("validator1").unwrap().get("ports").is_none());
        assert!(services.get("rpcnode1").unwrap().get("ports").is_some());
        Ok(())
    }

    #[test]
    fn nodes_receive_sequential_addresses_from_the_offset() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cfg = test_config(dir.path());
        let yaml = compose_yaml(&cfg)?;
        for address in ["172.16.239.11", "172.16.239.12", "172.16.239.13"] {
            assert!(yaml.contains(address), "missing {address}:\n{yaml}");
        }
        Ok(())
    }

    #[test]
    fn custom_settings_propagate_into_every_artifact() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut cfg = test_config(dir.path());
        cfg.settings.ports.collector = 9999;
        cfg.settings.ports.metrics = 9111;
        cfg.settings.networks.besu = "custom-net".into();

        let manifest = Manifest {
            schema_version: cfg.settings.schema.manifest,
            chain_id: cfg.chain_id,
            nodes: vec![Node {
                id: "validator1".into(),
                display_name: "validator1".into(),
                role: constants::VALIDATOR_ROLE.into(),
                validator_address: None,
                enode_id: None,
                rpc_url: "/rpc/validator1".into(),
                ws_url: "/ws/validator1".into(),
            }],
        };

        assert!(caddyfile(&cfg.settings, &manifest).contains("collector:9999"));
        assert!(prometheus(&cfg.settings, &manifest).contains("validator1:9111"));
        assert!(compose_yaml(&cfg)?.contains("custom-net"));
        Ok(())
    }

    /// The manifest must be served from outside the site root, so the gateway
    /// starts even when the visualizer bundle has never been built.
    #[test]
    fn the_manifest_is_served_from_outside_the_site_root() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cfg = test_config(dir.path());
        let manifest = Manifest {
            schema_version: cfg.settings.schema.manifest,
            chain_id: cfg.chain_id,
            nodes: Vec::new(),
        };
        let caddyfile = caddyfile(&cfg.settings, &manifest);
        assert!(caddyfile.contains(constants::CADDY_MANIFEST_DIR), "{caddyfile}");

        let yaml = compose_yaml(&cfg)?;
        assert!(yaml.contains(constants::CADDY_MANIFEST_TARGET), "{yaml}");
        assert!(
            !yaml.contains("/srv/network-manifest.json"),
            "the manifest must not mount inside the read-only bundle:\n{yaml}"
        );
        Ok(())
    }

    #[test]
    fn besu_config_uses_configured_ports() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = test_config(dir.path());
        cfg.settings.ports.rpc_http = 7545;
        let toml = besu_config(&cfg);
        assert!(toml.contains("rpc-http-port = 7545"), "{toml}");
        assert!(toml.contains("\"validator1\", \"validator2\""), "{toml}");
    }

    /// Bumping a version must not look like a topology change: that would force
    /// a chain wipe for what is only a container image swap.
    #[test]
    fn version_changes_do_not_alter_the_topology_record() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = test_config(dir.path());
        let mut bumped = test_config(dir.path());
        bumped.settings.versions.besu = "99.9.9".into();
        bumped.settings.images.grafana = "grafana/grafana:12".into();
        assert_eq!(topology_record(&cfg), topology_record(&bumped));
    }

    /// Derived key artifacts are reused only while they postdate the key, so a
    /// regenerated key always forces a fresh derivation.
    #[test]
    fn derived_artifacts_are_reused_only_while_current() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let key = dir.path().join("key");
        let derived = dir.path().join("key.address");
        fs::write(&key, "secret")?;
        assert!(!is_newer_than(&derived, &key), "missing artifact is stale");

        fs::write(&derived, "0xabc")?;
        assert!(is_newer_than(&derived, &key), "fresh artifact is reusable");

        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&key, "rotated")?;
        assert!(!is_newer_than(&derived, &key), "rotated key invalidates it");
        Ok(())
    }

    #[test]
    fn node_count_changes_alter_the_topology_record() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = test_config(dir.path());
        let mut resized = test_config(dir.path());
        resized.validators += 1;
        assert_ne!(topology_record(&cfg), topology_record(&resized));
    }

    #[test]
    fn random_private_keys_are_unique_hex() -> Result<()> {
        let first = random_private_key()?;
        let second = random_private_key()?;
        assert_eq!(first.len(), 64);
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(first, second);
        Ok(())
    }

    #[test]
    fn plugin_properties_drift_is_reported() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(constants::PLUGIN_PROPERTIES_FILE);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, "besuVersion=1.2.3\npluginVersion=0.1.0\n")?;
        let error = check_plugin_properties(dir.path(), &Settings::default())
            .expect_err("drift must be reported");
        assert!(error.to_string().contains("besuVersion"));
        Ok(())
    }

    #[test]
    fn matching_plugin_properties_pass() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let settings = Settings::default();
        let path = dir.path().join(constants::PLUGIN_PROPERTIES_FILE);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(
            &path,
            format!(
                "besuVersion={}\npluginVersion={}\n",
                settings.versions.besu, settings.versions.plugin
            ),
        )?;
        check_plugin_properties(dir.path(), &settings)
    }
}
