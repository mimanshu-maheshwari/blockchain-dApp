//! Values that are genuinely fixed: repository layout, container-internal paths
//! defined by the upstream images, and external CLI vocabulary.
//!
//! Anything a user might reasonably want to change — versions, images, ports,
//! network names, node-name prefixes, topology — lives in `besu-net.toml` and is
//! reached through [`crate::settings::Settings`].

// -- Repository layout (relative to the project root) -------------------------

pub(crate) const CONFIG_DIR: &str = "config";
pub(crate) const NODES_DIR: &str = "config/nodes";
pub(crate) const RUNTIME_DIR: &str = ".runtime/besu-net";
pub(crate) const GRAFANA_RUNTIME_DIR: &str = ".runtime/grafana";
pub(crate) const COMPOSE_FILE: &str = "compose.generated.yaml";
pub(crate) const OBSERVER_COMPOSE_FILE: &str = "compose.observer.generated.yaml";
pub(crate) const MANIFEST_FILE: &str = "config/network-manifest.json";
pub(crate) const STATIC_NODES_FILE: &str = "config/besu/static-nodes.json";
pub(crate) const GENERATED_CONFIG_FILE: &str = "config/besu/config.generated.toml";
pub(crate) const CADDYFILE: &str = "Caddyfile.generated";
pub(crate) const PROMETHEUS_CONFIG: &str = "prometheus.generated.yml";
pub(crate) const ENV_FILE: &str = ".env";
pub(crate) const BESU_CONFIG_DIR: &str = "besu";
pub(crate) const NETWORK_FILES_DIR: &str = "networkFiles";
pub(crate) const KEYS_DIR: &str = "keys";
pub(crate) const QBFT_CONFIG_FILE: &str = "qbftConfigFile.json";
pub(crate) const QBFT_GENERATED_FILE: &str = "qbftConfig.generated.json";
pub(crate) const STATIC_NODES_BASENAME: &str = "static-nodes.json";
pub(crate) const GENERATED_CONFIG_BASENAME: &str = "config.generated.toml";
pub(crate) const KEY_FILE: &str = "key";
pub(crate) const PUBLIC_KEY_FILE: &str = "key.pub";
pub(crate) const GENESIS_FILE: &str = "genesis.json";
pub(crate) const TOPOLOGY_FILE: &str = "topology.json";

pub(crate) const PLUGIN_DIR: &str = "besu-observer-plugin";
pub(crate) const PLUGIN_LIBS_DIR: &str = "besu-observer-plugin/build/libs";
pub(crate) const PLUGIN_PROPERTIES_FILE: &str = "besu-observer-plugin/gradle.properties";
pub(crate) const VISUALIZER_DIR: &str = "visualizer";
pub(crate) const VISUALIZER_DIST_DIR: &str = "visualizer/dist";
pub(crate) const COLLECTOR_DIR: &str = "collector";

// -- Container-internal paths, fixed by the upstream images -------------------

pub(crate) const CONTAINER_DATA_DIR: &str = "/data";
pub(crate) const CONTAINER_WORK_DIR: &str = "/work";
pub(crate) const CONTAINER_GENESIS: &str = "/config/genesis.json";
pub(crate) const CONTAINER_STATIC_NODES: &str = "/config/static-nodes.json";
pub(crate) const CONTAINER_CONFIG_TOML: &str = "/config/config.toml";
pub(crate) const CONTAINER_KEY_FILE: &str = "/data/key";
pub(crate) const CONTAINER_PLUGIN_JAR: &str = "/opt/besu/plugins/besu-observer-plugin.jar";
pub(crate) const BESU_ENTRYPOINT: &str = "/opt/besu/bin/besu";
pub(crate) const CONTAINER_SHELL: &str = "/bin/bash";
pub(crate) const PROMETHEUS_CONFIG_TARGET: &str = "/etc/prometheus/prometheus.yml";
pub(crate) const GRAFANA_DATA_DIR: &str = "/var/lib/grafana";
pub(crate) const GRAFANA_DASHBOARD_DIR: &str = "/var/lib/grafana/dashboards";
pub(crate) const GRAFANA_PROVISIONING_DIR: &str = "/etc/grafana/provisioning";
pub(crate) const CADDY_SITE_ROOT: &str = "/srv";
pub(crate) const CADDYFILE_TARGET: &str = "/etc/caddy/Caddyfile";
/// The manifest is served from outside the site root. Mounting it inside `/srv`
/// requires the mountpoint to already exist in the read-only bundle bind, which
/// fails whenever the bundle has not been built yet.
pub(crate) const CADDY_MANIFEST_DIR: &str = "/etc/caddy/manifest";
pub(crate) const CADDY_MANIFEST_TARGET: &str = "/etc/caddy/manifest/network-manifest.json";
pub(crate) const MANIFEST_ROUTE: &str = "/network-manifest.json";

// -- Gateway route prefixes ---------------------------------------------------

pub(crate) const RPC_PATH_PREFIX: &str = "/rpc/";
pub(crate) const WS_PATH_PREFIX: &str = "/ws/";
pub(crate) const COLLECTOR_PATH_PREFIX: &str = "/collector/";
pub(crate) const COLLECTOR_OBSERVATIONS_PATH: &str = "/api/v1/observations";

// -- Roles --------------------------------------------------------------------

pub(crate) const VALIDATOR_ROLE: &str = "validator";
pub(crate) const RPC_ROLE: &str = "rpc";

// -- External command vocabulary ----------------------------------------------

pub(crate) const DOCKER_BINARY: &str = "docker";
pub(crate) const DOCKER_RUN: &str = "run";
pub(crate) const DOCKER_REMOVE: &str = "--rm";
pub(crate) const DOCKER_NETWORK_COMMAND: &str = "network";
pub(crate) const DOCKER_INSPECT_COMMAND: &str = "inspect";
pub(crate) const DOCKER_FORMAT_FLAG: &str = "--format";
pub(crate) const DOCKER_SUBNET_FORMAT: &str = "{{(index .IPAM.Config 0).Subnet}}";
pub(crate) const USER_FLAG: &str = "--user";
pub(crate) const ENTRYPOINT_FLAG: &str = "--entrypoint";
pub(crate) const WORKDIR_FLAG: &str = "-w";
pub(crate) const MOUNT_FLAG: &str = "--mount";
pub(crate) const SHELL_FLAG: &str = "-lc";
pub(crate) const ROOT_USER: &str = "0:0";
pub(crate) const CLEANUP_COMMAND: &str = "rm -rf /data/* /data/.[!.]* /data/..?*";

pub(crate) const COMPOSE_COMMAND: &str = "compose";
pub(crate) const COMPOSE_FILE_FLAG: &str = "-f";
pub(crate) const COMPOSE_UP: &str = "up";
pub(crate) const COMPOSE_DOWN: &str = "down";
pub(crate) const COMPOSE_STATUS: &str = "ps";
pub(crate) const COMPOSE_LOGS: &str = "logs";
pub(crate) const COMPOSE_PROFILE_FLAG: &str = "--profile";
pub(crate) const OBSERVER_PROFILE: &str = "observer";
pub(crate) const FOLLOW_FLAG: &str = "-f";
pub(crate) const DETACH_FLAG: &str = "-d";
pub(crate) const BUILD_FLAG: &str = "--build";

pub(crate) const GRADLE_BINARY: &str = "gradle";
pub(crate) const GRADLE_WRAPPER_UNIX: &str = "gradlew";
pub(crate) const GRADLE_WRAPPER_WINDOWS: &str = "gradlew.bat";
pub(crate) const TRUNK_BINARY: &str = "trunk";
pub(crate) const CARGO_BINARY: &str = "cargo";
pub(crate) const JAVA_BINARY: &str = "java";

pub(crate) const BESU_OPERATOR_COMMAND: &str = "operator";
pub(crate) const BESU_GENERATE_CONFIG: &str = "generate-blockchain-config";
pub(crate) const BESU_PUBLIC_KEY_COMMAND: &str = "public-key";
pub(crate) const BESU_EXPORT: &str = "export";
pub(crate) const BESU_EXPORT_ADDRESS: &str = "export-address";
pub(crate) const CONFIG_FILE_FLAG: &str = "--config-file";
pub(crate) const TO_FLAG: &str = "--to";
pub(crate) const NODE_PRIVATE_KEY_FLAG: &str = "--node-private-key-file";
pub(crate) const PRIVATE_KEY_FILE_NAME_FLAG: &str = "--private-key-file-name";

pub(crate) const HEX_PREFIX: &str = "0x";
