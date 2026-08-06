//! Typed Docker Compose model.
//!
//! Compose files are built as Rust values and serialized with `serde_yaml`
//! rather than assembled from escaped string literals. That removes a whole
//! class of quoting and indentation bugs, and makes every emitted value a field
//! fed from [`crate::settings::Settings`].
//!
//! YAML anchors (the previous `x-besu-def`/`<<: *besu-def` pair) are not
//! representable through Serde, so the shared Besu service fields are inlined
//! into each service by [`crate::generate`]. Compose semantics are unchanged.

use serde::{Serialize, Serializer};
use std::collections::BTreeMap;

/// Serialize an ordered pair list as a YAML mapping, preserving insertion order
/// so validators are emitted before RPC nodes.
fn ordered_map<S, V>(items: &[(String, V)], serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
    V: Serialize,
{
    serializer.collect_map(items.iter().map(|(key, value)| (key, value)))
}

#[derive(Debug, Serialize, Default)]
pub struct ComposeFile {
    #[serde(serialize_with = "ordered_map")]
    pub services: Vec<(String, Service)>,
    #[serde(skip_serializing_if = "Vec::is_empty", serialize_with = "ordered_map")]
    pub networks: Vec<(String, Network)>,
}

#[derive(Debug, Serialize, Default)]
pub struct Service {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profiles: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<Build>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env_file: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entrypoint: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ports: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volumes: Option<Vec<Volume>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depends_on: Option<BTreeMap<String, DependsOn>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub networks: Option<ServiceNetworks>,
}

#[derive(Debug, Serialize)]
pub struct Build {
    pub context: String,
    pub dockerfile: String,
}

#[derive(Debug, Serialize)]
pub struct DependsOn {
    pub condition: String,
}

/// Compose accepts both the short `host:container:ro` form and the explicit
/// long form. The long form is used where extra options are needed.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Volume {
    Short(String),
    Bind(BindMount),
}

impl Volume {
    /// A read-only bind of a project-relative host path.
    pub fn read_only(source: &str, target: &str) -> Self {
        Self::Short(format!("{source}:{target}:ro"))
    }

    /// A writable bind of a project-relative host path.
    pub fn writable(source: &str, target: &str) -> Self {
        Self::Short(format!("{source}:{target}"))
    }
}

#[derive(Debug, Serialize)]
pub struct BindMount {
    #[serde(rename = "type")]
    pub kind: String,
    pub source: String,
    pub target: String,
    pub read_only: bool,
    pub bind: BindOptions,
}

impl BindMount {
    /// Bind a file that must already exist; Docker otherwise silently creates a
    /// directory in its place, which fails confusingly at container start.
    pub fn existing_file(source: String, target: &str) -> Self {
        Self {
            kind: "bind".into(),
            source,
            target: target.into(),
            read_only: true,
            bind: BindOptions {
                create_host_path: false,
            },
        }
    }
}

#[derive(Debug, Serialize)]
pub struct BindOptions {
    pub create_host_path: bool,
}

/// Either a plain list of network names, or a mapping carrying per-network
/// options such as a static address.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum ServiceNetworks {
    List(Vec<String>),
    Detailed(#[serde(serialize_with = "ordered_map")] Vec<(String, NetworkAttachment)>),
}

#[derive(Debug, Serialize, Default)]
pub struct NetworkAttachment {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipv4_address: Option<String>,
}

#[derive(Debug, Serialize, Default)]
pub struct Network {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub driver: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipam: Option<Ipam>,
}

#[derive(Debug, Serialize)]
pub struct Ipam {
    pub config: Vec<IpamConfig>,
}

#[derive(Debug, Serialize)]
pub struct IpamConfig {
    pub subnet: String,
}

impl ComposeFile {
    pub fn to_yaml(&self) -> anyhow::Result<String> {
        Ok(serde_yaml::to_string(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn services_keep_insertion_order() {
        let file = ComposeFile {
            services: vec![
                ("validator1".into(), Service::default()),
                ("rpcnode1".into(), Service::default()),
            ],
            networks: Vec::new(),
        };
        let yaml = file.to_yaml().unwrap();
        let validator = yaml.find("validator1").unwrap();
        let rpc = yaml.find("rpcnode1").unwrap();
        assert!(validator < rpc, "validators must precede RPC nodes:\n{yaml}");
    }

    #[test]
    fn empty_optional_fields_are_omitted() {
        let file = ComposeFile {
            services: vec![("solo".into(), Service::default())],
            networks: Vec::new(),
        };
        let yaml = file.to_yaml().unwrap();
        assert!(!yaml.contains("null"), "no explicit nulls:\n{yaml}");
        assert!(!yaml.contains("networks:"), "empty networks omitted:\n{yaml}");
    }

    #[test]
    fn detailed_networks_carry_static_addresses() {
        let service = Service {
            networks: Some(ServiceNetworks::Detailed(vec![(
                "test-besu-network".into(),
                NetworkAttachment {
                    ipv4_address: Some("172.16.239.11".into()),
                },
            )])),
            ..Default::default()
        };
        let yaml = serde_yaml::to_string(&service).unwrap();
        assert!(yaml.contains("ipv4_address: 172.16.239.11"), "{yaml}");
    }

    #[test]
    fn volume_helpers_render_compose_short_form() {
        let read_only = serde_yaml::to_string(&Volume::read_only("./a", "/b")).unwrap();
        assert_eq!(read_only.trim(), "./a:/b:ro");
        let writable = serde_yaml::to_string(&Volume::writable("./a", "/b")).unwrap();
        assert_eq!(writable.trim(), "./a:/b");
    }
}
