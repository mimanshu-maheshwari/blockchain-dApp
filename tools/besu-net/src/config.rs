use crate::constants;
use crate::settings::Settings;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

/// A fully resolved network description: the [`Settings`] baseline with CLI
/// overrides applied on top.
#[derive(Debug, Clone)]
pub struct NetworkConfig {
    pub root: PathBuf,
    pub settings: Settings,
    pub validators: u16,
    pub rpc_nodes: u16,
    pub chain_id: u64,
    pub p2p_port: u16,
    pub subnet: String,
    pub force: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Manifest {
    pub schema_version: u32,
    pub chain_id: u64,
    pub nodes: Vec<Node>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Node {
    pub id: String,
    pub display_name: String,
    pub role: String,
    pub validator_address: Option<String>,
    pub enode_id: Option<String>,
    pub rpc_url: String,
    pub ws_url: String,
}

impl NetworkConfig {
    /// Build a config from `settings`, letting any explicitly supplied CLI
    /// argument win over the corresponding settings value.
    pub fn from_args(root: &Path, settings: Settings, args: impl ConfigArgs) -> Result<Self> {
        let cfg = Self {
            root: root.to_path_buf(),
            validators: args.validators().unwrap_or(settings.topology.validators),
            rpc_nodes: args.rpc_nodes().unwrap_or(settings.topology.rpc_nodes),
            chain_id: args.chain_id().unwrap_or(settings.topology.chain_id),
            p2p_port: args.p2p_port().unwrap_or(settings.topology.p2p_port),
            subnet: args
                .subnet()
                .unwrap_or_else(|| settings.topology.subnet.clone()),
            force: args.force(),
            settings,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<()> {
        if self.validators == 0 {
            bail!("--validators must be at least 1");
        }
        if self.rpc_nodes == 0 {
            bail!("--rpc-nodes must be at least 1");
        }
        if self.p2p_port == 0 {
            bail!("--p2p-port must be non-zero");
        }
        let (network, prefix) = self.subnet_parts()?;
        if prefix != 24 || network.octets()[3] != 0 {
            bail!("--subnet must currently be an IPv4 /24 network");
        }
        let last_octet = u32::from(self.settings.topology.ip_offset)
            + u32::from(self.validators)
            + u32::from(self.rpc_nodes);
        if last_octet > 254 {
            bail!(
                "requested nodes exceed subnet capacity: {} nodes from offset {} would need host octet {last_octet}",
                self.validators + self.rpc_nodes,
                self.settings.topology.ip_offset
            );
        }
        Ok(())
    }

    pub fn subnet_parts(&self) -> Result<(Ipv4Addr, u8)> {
        let (address, prefix) = self.subnet.split_once('/').context("subnet must be CIDR")?;
        let ip: Ipv4Addr = address.parse().context("subnet must be an IPv4 address")?;
        let prefix: u8 = prefix.parse().context("subnet prefix must be numeric")?;
        Ok((ip, prefix))
    }

    pub fn node_ip(&self, ordinal: u16) -> Result<Ipv4Addr> {
        let (network, _) = self.subnet_parts()?;
        let mut octets = network.octets();
        octets[3] =
            u8::try_from(ordinal).map_err(|_| anyhow::anyhow!("subnet address overflow"))?;
        Ok(Ipv4Addr::from(octets))
    }

    /// Host octet assigned to the `ordinal`-th node (1-based, validators first).
    pub fn node_ordinal(&self, index_within_network: u16) -> u16 {
        self.settings.topology.ip_offset + index_within_network
    }

    pub fn config_dir(&self) -> PathBuf {
        self.root.join(constants::CONFIG_DIR)
    }

    pub fn nodes_dir(&self) -> PathBuf {
        self.root.join(constants::NODES_DIR)
    }

    pub fn validator_id(&self, index: u16) -> String {
        self.settings.validator_id(index)
    }

    pub fn rpc_id(&self, index: u16) -> String {
        self.settings.rpc_id(index)
    }

    /// Every node id in canonical order: validators, then RPC nodes.
    pub fn node_ids(&self) -> Vec<String> {
        (1..=self.validators)
            .map(|i| self.validator_id(i))
            .chain((1..=self.rpc_nodes).map(|i| self.rpc_id(i)))
            .collect()
    }
}

/// CLI-supplied overrides. `None` means "not specified, use the settings value",
/// which is why every accessor is optional.
pub trait ConfigArgs {
    fn validators(&self) -> Option<u16>;
    fn rpc_nodes(&self) -> Option<u16>;
    fn chain_id(&self) -> Option<u64>;
    fn p2p_port(&self) -> Option<u16>;
    fn subnet(&self) -> Option<String>;
    fn force(&self) -> bool;
}

impl ConfigArgs for crate::NetworkArgs {
    fn validators(&self) -> Option<u16> {
        self.validators
    }
    fn rpc_nodes(&self) -> Option<u16> {
        self.rpc_nodes
    }
    fn chain_id(&self) -> Option<u64> {
        self.chain_id
    }
    fn p2p_port(&self) -> Option<u16> {
        self.p2p_port
    }
    fn subnet(&self) -> Option<String> {
        self.subnet.clone()
    }
    fn force(&self) -> bool {
        self.force
    }
}

pub fn load_manifest(root: &Path) -> Result<Manifest> {
    let path = root.join(constants::MANIFEST_FILE);
    let data =
        std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    Ok(serde_json::from_str(&data)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> NetworkConfig {
        let settings = Settings::default();
        NetworkConfig {
            root: PathBuf::from("."),
            validators: settings.topology.validators,
            rpc_nodes: settings.topology.rpc_nodes,
            chain_id: settings.topology.chain_id,
            p2p_port: settings.topology.p2p_port,
            subnet: settings.topology.subnet.clone(),
            force: false,
            settings,
        }
    }

    struct Args {
        validators: Option<u16>,
        subnet: Option<String>,
    }

    impl ConfigArgs for Args {
        fn validators(&self) -> Option<u16> {
            self.validators
        }
        fn rpc_nodes(&self) -> Option<u16> {
            None
        }
        fn chain_id(&self) -> Option<u64> {
            None
        }
        fn p2p_port(&self) -> Option<u16> {
            None
        }
        fn subnet(&self) -> Option<String> {
            self.subnet.clone()
        }
        fn force(&self) -> bool {
            false
        }
    }

    #[test]
    fn accepts_dynamic_topology() {
        let mut cfg = config();
        cfg.validators = 5;
        cfg.rpc_nodes = 2;
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn rejects_zero_counts() {
        let mut cfg = config();
        cfg.validators = 0;
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn rejects_topology_that_overflows_the_subnet() {
        let mut cfg = config();
        cfg.validators = 250;
        assert!(cfg.validate().is_err());
    }

    /// CLI flags win over settings; unspecified flags fall through.
    #[test]
    fn cli_arguments_override_settings() {
        let settings = Settings::default();
        let cfg = NetworkConfig::from_args(
            Path::new("."),
            settings.clone(),
            Args {
                validators: Some(6),
                subnet: None,
            },
        )
        .unwrap();
        assert_eq!(cfg.validators, 6);
        assert_eq!(cfg.rpc_nodes, settings.topology.rpc_nodes);
        assert_eq!(cfg.subnet, settings.topology.subnet);
    }

    #[test]
    fn node_ids_list_validators_then_rpc_nodes() {
        let mut cfg = config();
        cfg.validators = 2;
        cfg.rpc_nodes = 2;
        assert_eq!(
            cfg.node_ids(),
            vec!["validator1", "validator2", "rpcnode1", "rpcnode2"]
        );
    }
}
