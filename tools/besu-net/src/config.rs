use crate::constants;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct NetworkConfig {
    pub root: PathBuf,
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
    pub fn from_args(root: &Path, args: impl ConfigArgs) -> Result<Self> {
        let cfg = Self {
            root: root.to_path_buf(),
            validators: args.validators(),
            rpc_nodes: args.rpc_nodes(),
            chain_id: args.chain_id(),
            p2p_port: args.p2p_port(),
            subnet: args.subnet(),
            force: args.force(),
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
        if (self.validators as u32 + self.rpc_nodes as u32 + 32) > 254 {
            bail!("requested nodes exceed subnet capacity");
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
    pub fn config_dir(&self) -> PathBuf {
        self.root.join(constants::CONFIG_DIR)
    }
    pub fn nodes_dir(&self) -> PathBuf {
        self.root.join(constants::NODES_DIR)
    }
    pub fn besu_bin(&self) -> String {
        std::env::var("BESU_BIN_PATH").unwrap_or_else(|_| constants::BESU_BINARY.into())
    }
}

pub trait ConfigArgs {
    fn validators(&self) -> u16;
    fn rpc_nodes(&self) -> u16;
    fn chain_id(&self) -> u64;
    fn p2p_port(&self) -> u16;
    fn subnet(&self) -> String;
    fn force(&self) -> bool;
}
impl ConfigArgs for crate::NetworkArgs {
    fn validators(&self) -> u16 {
        self.validators
    }
    fn rpc_nodes(&self) -> u16 {
        self.rpc_nodes
    }
    fn chain_id(&self) -> u64 {
        self.chain_id
    }
    fn p2p_port(&self) -> u16 {
        self.p2p_port
    }
    fn subnet(&self) -> String {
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
        NetworkConfig {
            root: PathBuf::from("."),
            validators: 4,
            rpc_nodes: 1,
            chain_id: 1337,
            p2p_port: 30303,
            subnet: "172.16.239.0/24".into(),
            force: false,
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
}
