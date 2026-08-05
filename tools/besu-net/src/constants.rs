pub(crate) const DEFAULT_SUBNET: &str = "172.16.239.0/24";
pub(crate) const DEFAULT_CHAIN_ID: u64 = 1337;
pub(crate) const DEFAULT_P2P_PORT: u16 = 30303;
pub(crate) const DEFAULT_VALIDATORS: u16 = 4;
pub(crate) const DEFAULT_RPC_NODES: u16 = 1;
pub(crate) const VALIDATOR_PREFIX: &str = "validator";
pub(crate) const RPC_PREFIX: &str = "rpcnode";
pub(crate) const VALIDATOR_ROLE: &str = VALIDATOR_PREFIX;
pub(crate) const RPC_ROLE: &str = "rpc";
pub(crate) const CONFIG_DIR: &str = "config";
pub(crate) const NODES_DIR: &str = "config/nodes";
pub(crate) const RUNTIME_DIR: &str = ".runtime/besu-net";
pub(crate) const GRAFANA_RUNTIME_DIR: &str = ".runtime/grafana";
pub(crate) const COMPOSE_FILE: &str = "compose.generated.yaml";
pub(crate) const OBSERVER_COMPOSE_FILE: &str = "compose.observer.generated.yaml";
pub(crate) const MANIFEST_FILE: &str = "config/network-manifest.json";
pub(crate) const STATIC_NODES_FILE: &str = "config/besu/static-nodes.json";
pub(crate) const GENERATED_CONFIG_FILE: &str = "config/besu/config.generated.toml";
pub(crate) const BESU_CONFIG_DIR: &str = "besu";
pub(crate) const STATIC_NODES_BASENAME: &str = "static-nodes.json";
pub(crate) const GENERATED_CONFIG_BASENAME: &str = "config.generated.toml";
pub(crate) const NETWORK_FILES_DIR: &str = "networkFiles";
pub(crate) const KEYS_DIR: &str = "keys";
pub(crate) const BESU_BINARY: &str = "besu";
pub(crate) const HEX_PREFIX: &str = "0x";
pub(crate) const BESU_IMAGE: &str = "hyperledger/besu:26.7.0";
pub(crate) const DOCKER_BINARY: &str = "docker";
pub(crate) const DOCKER_RUN: &str = "run";
pub(crate) const DOCKER_REMOVE: &str = "--rm";
pub(crate) const ROOT_USER: &str = "0:0";
pub(crate) const BASH_BINARY: &str = "/bin/bash";
pub(crate) const VOLUME_FLAG: &str = "-v";
pub(crate) const SHELL_FLAG: &str = "-lc";
pub(crate) const CLEANUP_COMMAND: &str = "rm -rf /data/* /data/.[!.]* /data/..?*";
pub(crate) const KEY_FILE: &str = "key";
pub(crate) const PUBLIC_KEY_FILE: &str = "key.pub";
pub(crate) const GENESIS_FILE: &str = "genesis.json";
pub(crate) const ENV_FILE: &str = ".env";
pub(crate) const TOPOLOGY_FILE: &str = "topology.json";
pub(crate) const PUBLIC_KEY_COMMAND: &str = "public-key";
pub(crate) const TO_FLAG: &str = "--to";
pub(crate) const NODE_PRIVATE_KEY_FLAG: &str = "--node-private-key-file";
pub(crate) const RPC_PATH_PREFIX: &str = "/rpc/";
pub(crate) const WS_PATH_PREFIX: &str = "/ws/";
pub(crate) const COMPOSE_UP: &str = "up";
pub(crate) const COMPOSE_FILE_FLAG: &str = "-f";
pub(crate) const USER_FLAG: &str = "--user";
pub(crate) const ENTRYPOINT_FLAG: &str = "--entrypoint";
pub(crate) const MOUNT_FORMAT: &str = "{}:/data";

pub(crate) fn validator_id(index: u16) -> String {
    format!("{VALIDATOR_PREFIX}{index}")
}

pub(crate) fn rpc_id(index: u16) -> String {
    format!("{RPC_PREFIX}{index}")
}

pub(crate) const COMPOSE_COMMAND: &str = "compose";
pub(crate) const COMPOSE_DOWN: &str = "down";
pub(crate) const COMPOSE_STATUS: &str = "ps";
pub(crate) const COMPOSE_LOGS: &str = "logs";
pub(crate) const COMPOSE_PROFILE_FLAG: &str = "--profile";
pub(crate) const OBSERVER_PROFILE: &str = "observer";
pub(crate) const FOLLOW_FLAG: &str = "-f";
pub(crate) const BASH_COMMAND: &str = "bash";
pub(crate) const DOCKER_NETWORK_COMMAND: &str = "network";
pub(crate) const DOCKER_INSPECT_COMMAND: &str = "inspect";
pub(crate) const DOCKER_FORMAT_FLAG: &str = "--format";
pub(crate) const BESU_NETWORK_NAME: &str = "test-besu-network";
pub(crate) const CADDYFILE: &str = "Caddyfile.generated";
pub(crate) const PROMETHEUS_CONFIG: &str = "prometheus.generated.yml";
