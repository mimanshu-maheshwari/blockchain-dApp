use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub type NodeId = String;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct NetworkManifest {
    pub chain_id: u64,
    pub nodes: Vec<NodeDefinition>,
}

impl NetworkManifest {
    pub fn bundled() -> Self {
        serde_json::from_str(include_str!("../network.example.json"))
            .expect("bundled manifest must be valid")
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct NodeDefinition {
    pub id: NodeId,
    pub display_name: String,
    pub role: NodeRole,
    pub validator_address: Option<String>,
    pub enode_id: Option<String>,
    pub rpc_url: String,
    pub ws_url: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum NodeRole {
    Rpc,
    Validator,
    Observer,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Provenance {
    ObservedRpc,
    ObservedPlugin,
    Configured,
    Inferred,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Observation {
    pub observer_node: NodeId,
    pub browser_received_at: f64,
    pub source_timestamp: Option<u64>,
    pub provenance: Provenance,
    pub kind: ObservationKind,
    pub plugin_boot_id: Option<String>,
    pub sequence: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ObservationKind {
    PeerSnapshot {
        peers: BTreeSet<NodeId>,
    },
    HeadObserved {
        number: u64,
        hash: String,
    },
    PendingTransactionObserved {
        hash: String,
    },
    TransactionAdded {
        hash: String,
    },
    DroppedTransactionObserved {
        hash: String,
    },
    CanonicalBlock {
        number: u64,
        hash: String,
        transaction_count: usize,
    },
    ValidatorSet {
        current: Option<BTreeSet<String>>,
        pending: Option<BTreeSet<String>>,
    },
    SignerMetrics {
        block_number: u64,
        signers: Vec<String>,
    },
    CompletedRound {
        block_number: u64,
        round: Option<u64>,
    },
    TransportStatus {
        state: TransportState,
        detail: Option<String>,
    },
    TransportIssue {
        detail: String,
    },
    PeerConnected {
        peer_id: String,
        enode: String,
        inbound: bool,
    },
    PeerDisconnected {
        peer_id: String,
        enode: String,
        reason: String,
    },
    PeerMessageReceived {
        sender_peer: String,
        receiver_node: NodeId,
        message_type: String,
        message_code: u32,
        payload_size: usize,
        payload_hash: String,
        height: Option<u64>,
        round: Option<u64>,
        decoding: String,
    },
    EthMessageReceived {
        sender_peer: String,
        receiver_node: NodeId,
        message_type: String,
        message_code: u32,
        payload_size: usize,
        payload_hash: String,
        artifact_hash: Option<String>,
        decoding: String,
    },
    TransactionMessageReceived {
        sender_peer: String,
        receiver_node: NodeId,
        message_type: String,
        message_code: u32,
        payload_size: usize,
        payload_hash: String,
        transaction_hashes: Vec<String>,
        decoding: String,
    },
    BlockMessageReceived {
        sender_peer: String,
        receiver_node: NodeId,
        message_type: String,
        message_code: u32,
        payload_size: usize,
        payload_hash: String,
        block_hash: Option<String>,
        decoding: String,
    },
    BlockAccepted {
        number: u64,
        hash: String,
        transaction_count: usize,
    },
    ObserverHealth {
        queue_depth: usize,
        dropped_since_start: u64,
    },
}

impl ObservationKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::PeerSnapshot { .. } => "peer snapshot",
            Self::HeadObserved { .. } => "local head observed",
            Self::PendingTransactionObserved { .. } => "local transaction observed",
            Self::TransactionAdded { .. } => "local transaction accepted",
            Self::DroppedTransactionObserved { .. } => "dropped transaction",
            Self::CanonicalBlock { .. } => "local block accepted",
            Self::ValidatorSet { .. } => "validator set",
            Self::SignerMetrics { .. } => "signer metrics",
            Self::CompletedRound { .. } => "completed round",
            Self::TransportStatus { .. } => "transport",
            Self::TransportIssue { .. } => "transport issue",
            Self::PeerConnected { .. } => "peer connected",
            Self::PeerDisconnected { .. } => "peer disconnected",
            Self::PeerMessageReceived { .. } => "peer message received",
            Self::EthMessageReceived { .. } => "eth message received",
            Self::TransactionMessageReceived { .. } => "transaction received from peer",
            Self::BlockMessageReceived { .. } => "block received from peer",
            Self::BlockAccepted { .. } => "local block accepted",
            Self::ObserverHealth { .. } => "observer health",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum TransportState {
    #[default]
    Disconnected,
    Connecting,
    Subscribing,
    Reconciling,
    Live,
    Stale,
}

#[derive(Clone, Debug)]
pub struct TimelineEntry {
    pub sequence: u64,
    pub observation: Observation,
}

#[derive(Clone, Debug)]
pub enum AnimationKind {
    /// Local pending-pool observation; not a peer-to-peer propagation event.
    LocalTx,
    DroppedTx,
    /// Local block/head observation; no sender peer is known.
    LocalBlock,
    ProposerObserved,
    PeerAdded,
    PeerRemoved,
    PeerMessage,
}

#[derive(Clone, Debug)]
pub struct Animation {
    pub node: NodeId,
    pub peer: Option<NodeId>,
    pub kind: AnimationKind,
    pub started_at: f64,
    pub label: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct NodeSnapshot {
    pub transport: TransportState,
    pub transport_detail: Option<String>,
    pub last_observed_at: Option<f64>,
    pub peers: BTreeSet<NodeId>,
    pub latest_head: Option<(u64, String)>,
    pub pending_seen: BTreeSet<String>,
}
