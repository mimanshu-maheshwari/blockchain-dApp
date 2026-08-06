//! Layered configuration for the local Besu network.
//!
//! Values resolve lowest-to-highest as: built-in defaults, then `besu-net.toml`
//! at the repository root, then `BESU_NET_*` environment variables, then CLI
//! flags (applied later by [`crate::config::NetworkConfig::from_args`]).
//!
//! Every section carries `#[serde(default)]` so a partial — or entirely absent —
//! `besu-net.toml` still yields a usable configuration.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::Path;
use std::str::FromStr;

pub const SETTINGS_FILE: &str = "besu-net.toml";

/// Prefix for environment variables that override file values.
const ENV_PREFIX: &str = "BESU_NET_";

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub versions: Versions,
    pub schema: Schema,
    pub images: Images,
    pub topology: Topology,
    pub ports: Ports,
    pub networks: Networks,
    pub names: Names,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Versions {
    pub besu: String,
    pub plugin: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Schema {
    pub observation: u16,
    pub manifest: u32,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Images {
    pub besu: String,
    pub prometheus: String,
    pub grafana: String,
    pub caddy: String,
    pub collector: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Topology {
    pub validators: u16,
    pub rpc_nodes: u16,
    pub chain_id: u64,
    pub p2p_port: u16,
    pub subnet: String,
    pub ip_offset: u16,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Ports {
    pub gateway: u16,
    pub grafana: u16,
    pub prometheus: u16,
    pub rpc_base: u16,
    pub rpc_stride: u16,
    pub rpc_http: u16,
    pub rpc_ws: u16,
    pub graphql: u16,
    pub metrics: u16,
    pub collector: u16,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Networks {
    pub besu: String,
    pub observer: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Names {
    pub validator_prefix: String,
    pub rpc_prefix: String,
}

impl Default for Versions {
    fn default() -> Self {
        Self {
            besu: "26.7.0".into(),
            plugin: "0.1.0".into(),
        }
    }
}

impl Default for Schema {
    fn default() -> Self {
        Self {
            observation: 2,
            manifest: 1,
        }
    }
}

impl Default for Images {
    fn default() -> Self {
        Self {
            besu: "hyperledger/besu".into(),
            prometheus: "prom/prometheus:latest".into(),
            grafana: "grafana/grafana:latest".into(),
            caddy: "caddy:2.10-alpine".into(),
            collector: "besu-observation-collector".into(),
        }
    }
}

impl Default for Topology {
    fn default() -> Self {
        Self {
            validators: 4,
            rpc_nodes: 1,
            chain_id: 1337,
            p2p_port: 30303,
            subnet: "172.16.239.0/24".into(),
            ip_offset: 10,
        }
    }
}

impl Default for Ports {
    fn default() -> Self {
        Self {
            gateway: 8080,
            grafana: 3000,
            prometheus: 9090,
            rpc_base: 8545,
            rpc_stride: 10,
            rpc_http: 8545,
            rpc_ws: 8546,
            graphql: 8547,
            metrics: 9545,
            collector: 9080,
        }
    }
}

impl Default for Networks {
    fn default() -> Self {
        Self {
            besu: "test-besu-network".into(),
            observer: "besu-observer-network".into(),
        }
    }
}

impl Default for Names {
    fn default() -> Self {
        Self {
            validator_prefix: "validator".into(),
            rpc_prefix: "rpcnode".into(),
        }
    }
}

impl Settings {
    /// Load `besu-net.toml` from `root`, falling back to built-in defaults when
    /// the file is absent, then apply `BESU_NET_*` environment overrides.
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(SETTINGS_FILE);
        let mut settings = if path.exists() {
            let raw = std::fs::read_to_string(&path)
                .with_context(|| format!("read {}", path.display()))?;
            toml::from_str(&raw).with_context(|| format!("parse {}", path.display()))?
        } else {
            Self::default()
        };
        settings.apply_env(|key| std::env::var(key).ok())?;
        settings.validate()?;
        Ok(settings)
    }

    /// Overlay `BESU_NET_<SECTION>_<FIELD>` overrides sourced from `lookup`.
    ///
    /// `lookup` is injected rather than read directly from the process
    /// environment so the precedence rules stay testable.
    fn apply_env(&mut self, lookup: impl Fn(&str) -> Option<String>) -> Result<()> {
        override_str(&lookup, "VERSIONS_BESU", &mut self.versions.besu);
        override_str(&lookup, "VERSIONS_PLUGIN", &mut self.versions.plugin);

        override_parsed(&lookup, "SCHEMA_OBSERVATION", &mut self.schema.observation)?;
        override_parsed(&lookup, "SCHEMA_MANIFEST", &mut self.schema.manifest)?;

        override_str(&lookup, "IMAGES_BESU", &mut self.images.besu);
        override_str(&lookup, "IMAGES_PROMETHEUS", &mut self.images.prometheus);
        override_str(&lookup, "IMAGES_GRAFANA", &mut self.images.grafana);
        override_str(&lookup, "IMAGES_CADDY", &mut self.images.caddy);
        override_str(&lookup, "IMAGES_COLLECTOR", &mut self.images.collector);

        override_parsed(&lookup, "VALIDATORS", &mut self.topology.validators)?;
        override_parsed(&lookup, "RPC_NODES", &mut self.topology.rpc_nodes)?;
        override_parsed(&lookup, "CHAIN_ID", &mut self.topology.chain_id)?;
        override_parsed(&lookup, "P2P_PORT", &mut self.topology.p2p_port)?;
        override_str(&lookup, "SUBNET", &mut self.topology.subnet);
        override_parsed(&lookup, "IP_OFFSET", &mut self.topology.ip_offset)?;

        override_parsed(&lookup, "PORTS_GATEWAY", &mut self.ports.gateway)?;
        override_parsed(&lookup, "PORTS_GRAFANA", &mut self.ports.grafana)?;
        override_parsed(&lookup, "PORTS_PROMETHEUS", &mut self.ports.prometheus)?;
        override_parsed(&lookup, "PORTS_RPC_BASE", &mut self.ports.rpc_base)?;
        override_parsed(&lookup, "PORTS_RPC_STRIDE", &mut self.ports.rpc_stride)?;
        override_parsed(&lookup, "PORTS_RPC_HTTP", &mut self.ports.rpc_http)?;
        override_parsed(&lookup, "PORTS_RPC_WS", &mut self.ports.rpc_ws)?;
        override_parsed(&lookup, "PORTS_GRAPHQL", &mut self.ports.graphql)?;
        override_parsed(&lookup, "PORTS_METRICS", &mut self.ports.metrics)?;
        override_parsed(&lookup, "PORTS_COLLECTOR", &mut self.ports.collector)?;

        override_str(&lookup, "NETWORKS_BESU", &mut self.networks.besu);
        override_str(&lookup, "NETWORKS_OBSERVER", &mut self.networks.observer);

        override_str(
            &lookup,
            "NAMES_VALIDATOR_PREFIX",
            &mut self.names.validator_prefix,
        );
        override_str(&lookup, "NAMES_RPC_PREFIX", &mut self.names.rpc_prefix);
        Ok(())
    }

    /// Reject settings that would produce unusable artifacts, independently of
    /// the per-network checks in [`crate::config::NetworkConfig::validate`].
    pub fn validate(&self) -> Result<()> {
        if self.versions.besu.trim().is_empty() {
            anyhow::bail!("[versions].besu must not be empty");
        }
        if self.versions.plugin.trim().is_empty() {
            anyhow::bail!("[versions].plugin must not be empty");
        }
        if self.names.validator_prefix.trim().is_empty()
            || self.names.rpc_prefix.trim().is_empty()
        {
            anyhow::bail!("[names] prefixes must not be empty");
        }
        if self.names.validator_prefix == self.names.rpc_prefix {
            anyhow::bail!("[names] validator_prefix and rpc_prefix must differ");
        }
        if self.ports.rpc_stride == 0 {
            anyhow::bail!("[ports].rpc_stride must be non-zero");
        }
        Ok(())
    }

    /// Fully qualified Besu image reference, e.g. `hyperledger/besu:26.7.0`.
    pub fn besu_image(&self) -> String {
        format!("{}:{}", self.images.besu, self.versions.besu)
    }

    /// Collector image reference, e.g. `besu-observation-collector:0.1.0`.
    pub fn collector_image(&self) -> String {
        format!("{}:{}", self.images.collector, self.versions.plugin)
    }

    pub fn validator_id(&self, index: u16) -> String {
        format!("{}{index}", self.names.validator_prefix)
    }

    pub fn rpc_id(&self, index: u16) -> String {
        format!("{}{index}", self.names.rpc_prefix)
    }

    /// Host port published for RPC node `index` (1-based). The WebSocket and
    /// GraphQL ports follow immediately above it.
    pub fn rpc_host_port(&self, index: u16) -> u16 {
        self.ports.rpc_base + (index - 1) * self.ports.rpc_stride
    }

    /// Environment file consumed by `docker compose` and by tooling outside the
    /// generator (Gradle, Hardhat) that cannot read TOML.
    pub fn env_file(&self) -> String {
        format!(
            "# Generated from {SETTINGS_FILE}. Do not edit; change {SETTINGS_FILE} instead.\n\
             BESU_VERSION={besu}\n\
             BESU_IMAGE={besu_image}\n\
             PLUGIN_VERSION={plugin}\n\
             PROMETHEUS_IMAGE={prometheus}\n\
             GRAFANA_IMAGE={grafana}\n\
             CADDY_IMAGE={caddy}\n\
             COLLECTOR_IMAGE={collector_image}\n\
             BESU_NET_CHAIN_ID={chain_id}\n\
             BESU_NET_PORTS_GATEWAY={gateway}\n",
            besu = self.versions.besu,
            besu_image = self.besu_image(),
            plugin = self.versions.plugin,
            prometheus = self.images.prometheus,
            grafana = self.images.grafana,
            caddy = self.images.caddy,
            collector_image = self.collector_image(),
            chain_id = self.topology.chain_id,
            gateway = self.ports.gateway,
        )
    }
}

fn override_str(lookup: &impl Fn(&str) -> Option<String>, suffix: &str, target: &mut String) {
    if let Some(value) = lookup(&format!("{ENV_PREFIX}{suffix}")) {
        *target = value;
    }
}

fn override_parsed<T>(
    lookup: &impl Fn(&str) -> Option<String>,
    suffix: &str,
    target: &mut T,
) -> Result<()>
where
    T: FromStr,
    T::Err: std::fmt::Display,
{
    let key = format!("{ENV_PREFIX}{suffix}");
    if let Some(value) = lookup(&key) {
        *target = value
            .parse()
            .map_err(|e| anyhow::anyhow!("{key}={value} is invalid: {e}"))?;
    }
    Ok(())
}

/// Resolve an executable name to something `Command::new` can launch on the
/// current platform, probing the Windows executable extensions.
///
/// Returns the first candidate found on `PATH`, or the bare name so the caller
/// still produces a recognisable "not found" error.
pub fn resolve_executable(name: &str) -> String {
    for candidate in executable_candidates(name) {
        if which(&candidate).is_some() {
            return candidate;
        }
    }
    name.to_owned()
}

/// True when `name` (or a platform variant of it) is present on `PATH`.
pub fn executable_exists(name: &str) -> bool {
    executable_candidates(name).any(|candidate| which(&candidate).is_some())
}

fn executable_candidates(name: &str) -> impl Iterator<Item = String> + '_ {
    let extensions: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    extensions.iter().map(move |ext| format!("{name}{ext}"))
}

fn which(name: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable_file(candidate))
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        return path
            .metadata()
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false);
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// The checked-in file must stay loadable and must agree with the defaults
    /// compiled into the binary, so a missing file behaves identically.
    #[test]
    fn repository_settings_match_builtin_defaults() {
        let raw = include_str!("../../../besu-net.toml");
        let parsed: Settings = toml::from_str(raw).expect("besu-net.toml must parse");
        assert_eq!(parsed, Settings::default());
    }

    #[test]
    fn missing_file_yields_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings::load(dir.path()).unwrap();
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn partial_file_keeps_defaults_for_absent_sections() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(SETTINGS_FILE),
            "[versions]\nbesu = \"27.0.0\"\n",
        )
        .unwrap();
        let settings = Settings::load(dir.path()).unwrap();
        assert_eq!(settings.versions.besu, "27.0.0");
        assert_eq!(settings.versions.plugin, Versions::default().plugin);
        assert_eq!(settings.topology, Topology::default());
    }

    #[test]
    fn environment_overrides_file() {
        let env = HashMap::from([
            ("BESU_NET_VERSIONS_BESU".to_owned(), "27.1.0".to_owned()),
            ("BESU_NET_VALIDATORS".to_owned(), "7".to_owned()),
        ]);
        let mut settings = Settings::default();
        settings
            .apply_env(|key| env.get(key).cloned())
            .expect("overrides apply");
        assert_eq!(settings.versions.besu, "27.1.0");
        assert_eq!(settings.topology.validators, 7);
        assert_eq!(settings.topology.rpc_nodes, Topology::default().rpc_nodes);
    }

    #[test]
    fn unparsable_environment_override_is_rejected() {
        let env = HashMap::from([("BESU_NET_VALIDATORS".to_owned(), "many".to_owned())]);
        let mut settings = Settings::default();
        assert!(settings.apply_env(|key| env.get(key).cloned()).is_err());
    }

    #[test]
    fn image_references_combine_repository_and_version() {
        let settings = Settings::default();
        assert_eq!(settings.besu_image(), "hyperledger/besu:26.7.0");
        assert_eq!(
            settings.collector_image(),
            "besu-observation-collector:0.1.0"
        );
    }

    #[test]
    fn rpc_host_ports_follow_base_and_stride() {
        let settings = Settings::default();
        assert_eq!(settings.rpc_host_port(1), 8545);
        assert_eq!(settings.rpc_host_port(2), 8555);
        assert_eq!(settings.rpc_host_port(3), 8565);
    }

    #[test]
    fn rejects_colliding_node_prefixes() {
        let mut settings = Settings::default();
        settings.names.rpc_prefix = settings.names.validator_prefix.clone();
        assert!(settings.validate().is_err());
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let err = toml::from_str::<Settings>("[versions]\nbesu = \"1\"\nbogus = \"2\"\n")
            .expect_err("unknown keys must fail");
        assert!(err.to_string().contains("bogus"));
    }
}
