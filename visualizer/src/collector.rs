use crate::domain::{Observation, ObservationKind, Provenance};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Snapshot {
    observations: Vec<Envelope>,
}
#[derive(Debug, Deserialize)]
struct Envelope {
    observer_node: String,
    plugin_boot_id: String,
    sequence: u64,
    #[allow(dead_code)]
    observed_at: String,
    observation: Payload,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Payload {
    PeerConnected {
        peer_id: String,
        enode: String,
        inbound: bool,
        #[allow(dead_code)]
        capabilities: Option<Vec<serde_json::Value>>,
        #[allow(dead_code)]
        remote_address: Option<String>,
    },
    PeerDisconnected {
        peer_id: String,
        enode: String,
        #[allow(dead_code)]
        initiated_by_peer: Option<bool>,
        #[allow(dead_code)]
        reason_code: Option<String>,
        reason: String,
    },
    PeerMessageReceived {
        sender_peer: String,
        receiver_node: String,
        #[allow(dead_code)]
        capability: Option<serde_json::Value>,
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
        receiver_node: String,
        #[allow(dead_code)]
        capability: Option<serde_json::Value>,
        message_type: String,
        message_code: u32,
        payload_size: usize,
        payload_hash: String,
        artifact_hash: Option<String>,
        decoding: String,
    },
    TransactionMessageReceived {
        sender_peer: String,
        receiver_node: String,
        #[allow(dead_code)]
        capability: Option<serde_json::Value>,
        message_type: String,
        message_code: u32,
        payload_size: usize,
        payload_hash: String,
        transaction_hashes: Vec<String>,
        decoding: String,
    },
    BlockMessageReceived {
        sender_peer: String,
        receiver_node: String,
        #[allow(dead_code)]
        capability: Option<serde_json::Value>,
        message_type: String,
        message_code: u32,
        payload_size: usize,
        payload_hash: String,
        block_hash: Option<String>,
        decoding: String,
    },
    BlockAccepted {
        block_hash: String,
        #[allow(dead_code)]
        parent_hash: String,
        number: u64,
        #[allow(dead_code)]
        timestamp: u64,
        transaction_count: usize,
        #[allow(dead_code)]
        event_type: String,
    },
    TransactionAdded {
        transaction_hash: String,
    },
    ObserverHealth {
        queue_depth: usize,
        dropped_since_start: u64,
    },
    #[serde(other)]
    Other,
}

fn convert(e: Envelope, now: f64) -> Option<Observation> {
    let kind = match e.observation {
        Payload::PeerConnected {
            peer_id,
            enode,
            inbound,
            ..
        } => ObservationKind::PeerConnected {
            peer_id,
            enode,
            inbound,
        },
        Payload::PeerDisconnected {
            peer_id,
            enode,
            reason,
            ..
        } => ObservationKind::PeerDisconnected {
            peer_id,
            enode,
            reason,
        },
        Payload::PeerMessageReceived {
            sender_peer,
            receiver_node,
            message_type,
            message_code,
            payload_size,
            payload_hash,
            height,
            round,
            decoding,
            ..
        } => ObservationKind::PeerMessageReceived {
            sender_peer,
            receiver_node,
            message_type,
            message_code,
            payload_size,
            payload_hash,
            height,
            round,
            decoding,
        },
        Payload::EthMessageReceived {
            sender_peer,
            receiver_node,
            message_type,
            message_code,
            payload_size,
            payload_hash,
            artifact_hash,
            decoding,
            ..
        } => ObservationKind::EthMessageReceived {
            sender_peer,
            receiver_node,
            message_type,
            message_code,
            payload_size,
            payload_hash,
            artifact_hash,
            decoding,
        },
        Payload::TransactionMessageReceived {
            sender_peer,
            receiver_node,
            message_type,
            message_code,
            payload_size,
            payload_hash,
            transaction_hashes,
            decoding,
            ..
        } => ObservationKind::TransactionMessageReceived {
            sender_peer,
            receiver_node,
            message_type,
            message_code,
            payload_size,
            payload_hash,
            transaction_hashes,
            decoding,
        },
        Payload::BlockMessageReceived {
            sender_peer,
            receiver_node,
            message_type,
            message_code,
            payload_size,
            payload_hash,
            block_hash,
            decoding,
            ..
        } => ObservationKind::BlockMessageReceived {
            sender_peer,
            receiver_node,
            message_type,
            message_code,
            payload_size,
            payload_hash,
            block_hash,
            decoding,
        },
        Payload::BlockAccepted {
            block_hash,
            number,
            transaction_count,
            ..
        } => ObservationKind::BlockAccepted {
            number,
            hash: block_hash,
            transaction_count,
        },
        Payload::TransactionAdded { transaction_hash } => ObservationKind::TransactionAdded {
            hash: transaction_hash,
        },
        Payload::ObserverHealth {
            queue_depth,
            dropped_since_start,
        } => ObservationKind::ObserverHealth {
            queue_depth,
            dropped_since_start,
        },
        Payload::Other => return None,
    };
    Some(Observation {
        observer_node: e.observer_node,
        browser_received_at: now,
        source_timestamp: None,
        provenance: Provenance::ObservedPlugin,
        kind,
        plugin_boot_id: Some(e.plugin_boot_id),
        sequence: Some(e.sequence),
    })
}

/// Parse a collector snapshot response. Unknown observation kinds are ignored safely.
pub fn parse_snapshot(text: &str, now: f64) -> Result<Vec<Observation>, String> {
    let snapshot: Snapshot = serde_json::from_str(text).map_err(|e| e.to_string())?;
    Ok(snapshot
        .observations
        .into_iter()
        .filter_map(|e| convert(e, now))
        .collect())
}

/// Parse one stream envelope. Returns `Err("stream_gap")` for the collector control message.
pub fn parse_stream_message(text: &str, now: f64) -> Result<Option<Observation>, String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if value.get("type").and_then(|v| v.as_str()) == Some("stream_gap") {
        return Err("stream_gap".into());
    }
    let envelope: Envelope = serde_json::from_value(value).map_err(|e| e.to_string())?;
    Ok(convert(envelope, now))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_peer_message_and_metadata() {
        let json = r#"{"observations":[{"schema_version":1,"observer_node":"validator1","plugin_boot_id":"boot","sequence":7,"observed_at":"2026-01-01T00:00:00Z","observation":{"kind":"peer_message_received","sender_peer":"0xpeer","receiver_node":"validator1","message_type":"prepare","message_code":19,"payload_size":10,"payload_hash":"0xhash","height":null,"round":null,"decoding":"raw_only"}}]}"#;
        let items = parse_snapshot(json, 3.0).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].sequence, Some(7));
        assert!(matches!(
            items[0].kind,
            ObservationKind::PeerMessageReceived { .. }
        ));
    }
    #[test]
    fn parses_transaction_and_block_propagation_events() {
        let json = r#"{"observations":[
          {"observer_node":"validator1","plugin_boot_id":"b","sequence":1,"observed_at":"now","observation":{"kind":"transaction_message_received","sender_peer":"peer2","receiver_node":"validator1","capability":null,"message_type":"Transactions","message_code":2,"payload_size":8,"payload_hash":"p","transaction_hashes":["0xtx"],"decoding":"decoded"}},
          {"observer_node":"validator1","plugin_boot_id":"b","sequence":2,"observed_at":"now","observation":{"kind":"block_accepted","block_hash":"0xblock","parent_hash":"0xparent","number":3,"timestamp":1,"transaction_count":1,"event_type":"canonical"}}
        ]}"#;
        let items = parse_snapshot(json, 1.0).unwrap();
        assert!(matches!(
            items[0].kind,
            ObservationKind::TransactionMessageReceived { .. }
        ));
        assert!(matches!(
            items[1].kind,
            ObservationKind::BlockAccepted { number: 3, .. }
        ));
    }
    #[test]
    fn parses_transaction_added() {
        let json = r#"{"observations":[{"observer_node":"validator1","plugin_boot_id":"b","sequence":1,"observed_at":"now","observation":{"kind":"transaction_added","transaction_hash":"0xtx"}}]}"#;
        let items = parse_snapshot(json, 1.0).unwrap();
        assert!(matches!(
            items[0].kind,
            ObservationKind::TransactionAdded { .. }
        ));
    }

    #[test]
    fn stream_gap_is_control_signal() {
        assert_eq!(
            parse_stream_message(
                r#"{"type":"stream_gap","reconcile_from":"/api/v1/snapshot"}"#,
                0.0
            )
            .unwrap_err(),
            "stream_gap"
        );
    }
}

use crate::domain::{NetworkManifest, TransportState};
use ewebsock::{Options, WsEvent, WsMessage, WsReceiver, WsSender};
use std::collections::HashMap;

/// Browser-side collector stream client. Snapshot reconciliation is requested through
/// `needs_snapshot`; callers should fetch `/collector/api/v1/snapshot` and feed it to
/// `apply_snapshot` after a gap or reconnect.
pub struct CollectorClient {
    sender: Option<WsSender>,
    receiver: Option<WsReceiver>,
    retry_at: f64,
    connected: bool,
    pub needs_snapshot: bool,
    pub stream_url: String,
    peer_aliases: HashMap<String, String>,
}
impl CollectorClient {
    pub fn new(manifest: &NetworkManifest) -> Self {
        let mut peer_aliases = HashMap::new();
        for n in &manifest.nodes {
            if let Some(e) = &n.enode_id {
                let id = e
                    .strip_prefix("enode://")
                    .unwrap_or(e)
                    .split('@')
                    .next()
                    .unwrap_or(e)
                    .to_ascii_lowercase();
                peer_aliases.insert(id, n.id.clone());
            }
        }
        Self {
            sender: None,
            receiver: None,
            retry_at: 0.0,
            connected: false,
            needs_snapshot: true,
            stream_url: "/collector/api/v1/stream".into(),
            peer_aliases,
        }
    }
    pub fn reconnect(&mut self, now: f64) {
        self.sender = None;
        self.receiver = None;
        self.connected = false;
        self.retry_at = now;
        self.needs_snapshot = true;
    }
    pub fn apply_snapshot(&mut self, text: &str, now: f64) -> Result<Vec<Observation>, String> {
        let mut out = parse_snapshot(text, now)?;
        self.needs_snapshot = false;
        for o in &mut out {
            self.map_sender(o);
        }
        Ok(out)
    }
    pub fn tick(&mut self, now: f64) -> Vec<Observation> {
        let mut out = Vec::new();
        if self.receiver.is_none() && now >= self.retry_at {
            match ewebsock::connect(self.stream_url.clone(), Options::default()) {
                Ok((s, r)) => {
                    self.sender = Some(s);
                    self.receiver = Some(r);
                    self.connected = true;
                }
                Err(_) => {
                    self.retry_at = now + 5.0;
                }
            }
        }
        let mut events = Vec::new();
        if let Some(receiver) = &mut self.receiver {
            while let Some(event) = receiver.try_recv() {
                events.push(event);
            }
        }
        for event in events {
            match event {
                WsEvent::Opened => {
                    self.connected = true;
                }
                WsEvent::Message(WsMessage::Text(text)) => match parse_stream_message(&text, now) {
                    Ok(Some(mut o)) => {
                        self.map_sender(&mut o);
                        out.push(o);
                    }
                    Ok(None) => {}
                    Err(_) => {
                        self.needs_snapshot = true;
                    }
                },
                WsEvent::Closed | WsEvent::Error(_) => {
                    self.connected = false;
                    self.receiver = None;
                    self.sender = None;
                    self.retry_at = now + 2.0;
                    self.needs_snapshot = true;
                    break;
                }
                _ => {}
            }
        }
        out
    }
    fn map_sender(&self, o: &mut Observation) {
        let sender_peer = match &mut o.kind {
            ObservationKind::PeerMessageReceived { sender_peer, .. }
            | ObservationKind::EthMessageReceived { sender_peer, .. }
            | ObservationKind::TransactionMessageReceived { sender_peer, .. }
            | ObservationKind::BlockMessageReceived { sender_peer, .. } => Some(sender_peer),
            _ => None,
        };
        if let Some(sender_peer) = sender_peer {
            let key = sender_peer
                .strip_prefix("enode://")
                .unwrap_or(sender_peer)
                .split('@')
                .next()
                .unwrap_or(sender_peer)
                .to_ascii_lowercase();
            if let Some(id) = self.peer_aliases.get(&key) {
                *sender_peer = id.clone();
            }
        }
    }
    pub fn connected(&self) -> bool {
        self.connected
    }
    pub fn transport(&self) -> TransportState {
        if self.connected {
            TransportState::Live
        } else {
            TransportState::Stale
        }
    }
}
