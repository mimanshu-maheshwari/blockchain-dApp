use crate::domain::*;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

const HISTORY_LIMIT: usize = 2_000;
const ANIMATION_LIMIT: usize = 500;
const ANIMATION_SECONDS: f64 = 1.8;
const PEER_ANIMATION_SECONDS: f64 = 3.0;
const STALE_SECONDS: f64 = 5.0;
const PLUGIN_DEDUPE_LIMIT: usize = 50_000;

#[derive(Debug)]
pub struct NetworkState {
    pub manifest: NetworkManifest,
    pub nodes: BTreeMap<NodeId, NodeSnapshot>,
    pub timeline: VecDeque<TimelineEntry>,
    pub animations: VecDeque<Animation>,
    pub dropped_local_events: u64,
    pub latest_block: Option<(u64, String, usize)>,
    pub latest_observed_proposer: Option<NodeId>,
    pub current_validators: BTreeSet<String>,
    pub pending_validators: BTreeSet<String>,
    pub completed_rounds: BTreeMap<u64, Option<u64>>,
    pub signer_metrics: BTreeMap<u64, Vec<String>>,
    pub observer_queue_depth: usize,
    pub observer_dropped: u64,
    pub observer_gap: bool,
    next_sequence: u64,
    seen_plugin_events: HashSet<(String, String, u64)>,
    seen_plugin_order: VecDeque<(String, String, u64)>,
}

impl NetworkState {
    pub fn new(manifest: NetworkManifest) -> Self {
        let nodes = manifest
            .nodes
            .iter()
            .map(|node| (node.id.clone(), NodeSnapshot::default()))
            .collect();
        Self {
            manifest,
            nodes,
            timeline: VecDeque::new(),
            animations: VecDeque::new(),
            dropped_local_events: 0,
            latest_block: None,
            latest_observed_proposer: None,
            current_validators: BTreeSet::new(),
            pending_validators: BTreeSet::new(),
            completed_rounds: BTreeMap::new(),
            signer_metrics: BTreeMap::new(),
            observer_queue_depth: 0,
            observer_dropped: 0,
            observer_gap: false,
            next_sequence: 0,
            seen_plugin_events: HashSet::new(),
            seen_plugin_order: VecDeque::new(),
        }
    }

    pub fn apply(&mut self, observation: Observation) {
        if let (Some(boot), Some(sequence)) = (&observation.plugin_boot_id, observation.sequence) {
            let key = (observation.observer_node.clone(), boot.clone(), sequence);
            if !self.seen_plugin_events.insert(key.clone()) {
                return;
            }
            self.seen_plugin_order.push_back(key);
            if self.seen_plugin_order.len() > PLUGIN_DEDUPE_LIMIT {
                if let Some(expired) = self.seen_plugin_order.pop_front() {
                    self.seen_plugin_events.remove(&expired);
                }
            }
        }
        let node_id = observation.observer_node.clone();
        let at = observation.browser_received_at;
        let node = self.nodes.entry(node_id.clone()).or_default();
        if !matches!(observation.kind, ObservationKind::TransportIssue { .. }) {
            node.last_observed_at = Some(at);
        }

        match &observation.kind {
            ObservationKind::PeerSnapshot { peers } => {
                let old = std::mem::replace(&mut node.peers, peers.clone());
                for peer in peers.difference(&old) {
                    self.push_animation(Animation {
                        node: node_id.clone(),
                        peer: Some(peer.clone()),
                        kind: AnimationKind::PeerAdded,
                        started_at: at,
                        label: None,
                    });
                }
                for peer in old.difference(peers) {
                    self.push_animation(Animation {
                        node: node_id.clone(),
                        peer: Some(peer.clone()),
                        kind: AnimationKind::PeerRemoved,
                        started_at: at,
                        label: None,
                    });
                }
            }
            ObservationKind::HeadObserved { number, hash } => {
                node.latest_head = Some((*number, hash.clone()))
            }
            ObservationKind::TransactionAdded { hash } => {
                node.pending_seen.insert(hash.clone());
                self.push_animation(Animation {
                    node: node_id.clone(),
                    peer: None,
                    kind: AnimationKind::LocalTx,
                    started_at: at,
                    label: Some("LOCAL TX ACCEPTED".into()),
                });
            }
            ObservationKind::PendingTransactionObserved { hash } => {
                node.pending_seen.insert(hash.clone());
                self.push_animation(Animation {
                    node: node_id.clone(),
                    peer: None,
                    kind: AnimationKind::LocalTx,
                    started_at: at,
                    label: None,
                });
            }
            ObservationKind::DroppedTransactionObserved { hash } => {
                node.pending_seen.remove(hash);
                self.push_animation(Animation {
                    node: node_id.clone(),
                    peer: None,
                    kind: AnimationKind::DroppedTx,
                    started_at: at,
                    label: None,
                });
            }
            ObservationKind::CanonicalBlock {
                number,
                hash,
                transaction_count,
            } => {
                Self::update_latest_block(
                    &mut self.latest_block,
                    *number,
                    hash,
                    *transaction_count,
                );
                node.pending_seen.clear();
                self.push_animation(Animation {
                    node: node_id.clone(),
                    peer: None,
                    kind: AnimationKind::LocalBlock,
                    started_at: at,
                    label: None,
                });
            }
            ObservationKind::ValidatorSet { current, pending } => {
                if let Some(current) = current {
                    self.current_validators = current.clone();
                }
                if let Some(pending) = pending {
                    self.pending_validators = pending.clone();
                }
            }
            ObservationKind::SignerMetrics {
                block_number,
                signers,
            } => {
                self.signer_metrics.insert(*block_number, signers.clone());
            }
            ObservationKind::CompletedRound {
                block_number,
                round,
            } => {
                self.completed_rounds.insert(*block_number, *round);
            }
            ObservationKind::TransportStatus { state, detail } => {
                node.transport = *state;
                node.transport_detail = detail.clone();
            }
            ObservationKind::TransportIssue { detail } => {
                node.transport_detail = Some(detail.clone());
            }
            ObservationKind::PeerMessageReceived {
                sender_peer,
                receiver_node,
                message_type,
                ..
            } => {
                if message_type.to_ascii_lowercase().contains("proposal") {
                    self.latest_observed_proposer = mapped_peer_id(&self.manifest, sender_peer);
                    if let Some(proposer) = self.latest_observed_proposer.clone() {
                        let recent = self.animations.iter().any(|a| {
                            a.node == proposer
                                && matches!(a.kind, AnimationKind::ProposerObserved)
                                && at - a.started_at < 0.5
                        });
                        if !recent {
                            self.push_animation(Animation {
                                node: proposer,
                                peer: None,
                                kind: AnimationKind::ProposerObserved,
                                started_at: at,
                                label: Some("PROPOSER OBSERVED".into()),
                            });
                        }
                    }
                }
                if peer_maps_to_node(&self.manifest, sender_peer) {
                    let queued = self
                        .animations
                        .iter()
                        .filter(|a| {
                            a.node == *receiver_node
                                && a.peer.is_some()
                                && (a.started_at - at).abs() < 0.25
                        })
                        .count();
                    let scheduled_at = at + queued as f64 * 0.1;
                    self.push_animation(Animation {
                        node: receiver_node.clone(),
                        peer: Some(sender_peer.clone()),
                        kind: AnimationKind::PeerMessage,
                        started_at: scheduled_at,
                        label: Some(message_label(message_type)),
                    });
                }
            }
            // Generic ETH messages are diagnostic metadata only. Typed transaction
            // and block events below provide the canonical visual propagation pulse.
            ObservationKind::EthMessageReceived { .. } => {}
            ObservationKind::TransactionMessageReceived {
                sender_peer,
                receiver_node,
                message_type,
                ..
            }
            | ObservationKind::BlockMessageReceived {
                sender_peer,
                receiver_node,
                message_type,
                ..
            } => {
                if peer_maps_to_node(&self.manifest, sender_peer) {
                    let queued = self
                        .animations
                        .iter()
                        .filter(|a| {
                            a.node == *receiver_node
                                && a.peer.is_some()
                                && (a.started_at - at).abs() < 0.25
                        })
                        .count();
                    let scheduled_at = at + queued as f64 * 0.1;
                    self.push_animation(Animation {
                        node: receiver_node.clone(),
                        peer: Some(sender_peer.clone()),
                        kind: AnimationKind::PeerMessage,
                        started_at: scheduled_at,
                        label: Some(message_label(message_type)),
                    });
                }
            }
            ObservationKind::BlockAccepted {
                number,
                hash,
                transaction_count,
            } => {
                Self::update_latest_block(
                    &mut self.latest_block,
                    *number,
                    hash,
                    *transaction_count,
                );
                node.pending_seen.clear();
                self.push_animation(Animation {
                    node: node_id.clone(),
                    peer: None,
                    kind: AnimationKind::LocalBlock,
                    started_at: at,
                    label: Some("LOCAL BLOCK ACCEPTED".into()),
                });
            }
            ObservationKind::PeerConnected { peer_id, .. } => {
                self.push_animation(Animation {
                    node: node_id.clone(),
                    peer: Some(peer_id.clone()),
                    kind: AnimationKind::PeerAdded,
                    started_at: at,
                    label: None,
                });
            }
            ObservationKind::PeerDisconnected { peer_id, .. } => {
                self.push_animation(Animation {
                    node: node_id.clone(),
                    peer: Some(peer_id.clone()),
                    kind: AnimationKind::PeerRemoved,
                    started_at: at,
                    label: None,
                });
            }
            ObservationKind::ObserverHealth {
                queue_depth,
                dropped_since_start,
            } => {
                self.observer_queue_depth = *queue_depth;
                self.observer_dropped = *dropped_since_start;
            }
        }

        self.next_sequence += 1;
        if self.timeline.len() == HISTORY_LIMIT {
            self.timeline.pop_front();
            self.dropped_local_events += 1;
        }
        self.timeline.push_back(TimelineEntry {
            sequence: self.next_sequence,
            observation,
        });
    }

    fn update_latest_block(
        slot: &mut Option<(u64, String, usize)>,
        number: u64,
        hash: &str,
        transaction_count: usize,
    ) {
        if let Some((old_number, old_hash, old_count)) = slot.as_ref() {
            if *old_number == number && old_hash == hash && transaction_count == 0 && *old_count > 0
            {
                return;
            }
        }
        *slot = Some((number, hash.to_owned(), transaction_count));
    }

    fn push_animation(&mut self, animation: Animation) {
        if self.animations.len() == ANIMATION_LIMIT {
            self.animations.pop_front();
            self.dropped_local_events += 1;
        }
        self.animations.push_back(animation);
    }

    pub fn tick(&mut self, now: f64) {
        self.animations.retain(|animation| {
            let lifetime = if matches!(animation.kind, AnimationKind::PeerMessage) {
                PEER_ANIMATION_SECONDS
            } else {
                ANIMATION_SECONDS
            };
            now - animation.started_at <= lifetime
        });
        for node in self.nodes.values_mut() {
            if matches!(
                node.transport,
                TransportState::Live | TransportState::Reconciling
            ) && node
                .last_observed_at
                .is_some_and(|last| now - last > STALE_SECONDS)
            {
                node.transport = TransportState::Stale;
            }
        }
    }

    pub fn observed_edges(&self) -> BTreeMap<(NodeId, NodeId), BTreeSet<NodeId>> {
        let mut edges = BTreeMap::new();
        for (observer, snapshot) in &self.nodes {
            if snapshot.transport != TransportState::Live {
                continue;
            }
            for peer in &snapshot.peers {
                if !self.nodes.contains_key(peer) {
                    continue;
                }
                let key = if observer < peer {
                    (observer.clone(), peer.clone())
                } else {
                    (peer.clone(), observer.clone())
                };
                edges
                    .entry(key)
                    .or_insert_with(BTreeSet::new)
                    .insert(observer.clone());
            }
        }
        edges
    }

    pub fn clear_history(&mut self) {
        self.timeline.clear();
        self.animations.clear();
        self.dropped_local_events = 0;
    }
}

fn mapped_peer_id(manifest: &NetworkManifest, peer: &str) -> Option<NodeId> {
    let key = peer
        .strip_prefix("enode://")
        .unwrap_or(peer)
        .split('@')
        .next()
        .unwrap_or(peer)
        .to_ascii_lowercase();
    manifest
        .nodes
        .iter()
        .find(|n| {
            n.id == peer
                || n.enode_id
                    .as_deref()
                    .map(|e| e.to_ascii_lowercase().contains(&key))
                    .unwrap_or(false)
        })
        .map(|n| n.id.clone())
}

fn peer_maps_to_node(manifest: &NetworkManifest, peer: &str) -> bool {
    let key = peer
        .strip_prefix("enode://")
        .unwrap_or(peer)
        .split('@')
        .next()
        .unwrap_or(peer)
        .to_ascii_lowercase();
    manifest.nodes.iter().any(|n| {
        n.id == peer
            || n.enode_id
                .as_deref()
                .map(|e| e.to_ascii_lowercase().contains(&key))
                .unwrap_or(false)
    })
}

fn message_label(message_type: &str) -> String {
    let normalized = message_type.replace('_', " ").to_ascii_uppercase();
    format!("IN {normalized}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> NetworkManifest {
        NetworkManifest {
            chain_id: 1,
            nodes: vec![
                NodeDefinition {
                    id: "a".into(),
                    display_name: "a".into(),
                    role: NodeRole::Validator,
                    validator_address: None,
                    enode_id: None,
                    rpc_url: String::new(),
                    ws_url: String::new(),
                },
                NodeDefinition {
                    id: "b".into(),
                    display_name: "b".into(),
                    role: NodeRole::Validator,
                    validator_address: None,
                    enode_id: None,
                    rpc_url: String::new(),
                    ws_url: String::new(),
                },
            ],
        }
    }

    fn observation(node: &str, at: f64, kind: ObservationKind) -> Observation {
        Observation {
            observer_node: node.into(),
            browser_received_at: at,
            source_timestamp: None,
            provenance: Provenance::ObservedRpc,
            kind,
            plugin_boot_id: None,
            sequence: None,
        }
    }

    #[test]
    fn undirected_edge_preserves_observers() {
        let mut state = NetworkState::new(manifest());
        state.apply(observation(
            "a",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "b",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "a",
            1.0,
            ObservationKind::PeerSnapshot {
                peers: BTreeSet::from(["b".into()]),
            },
        ));
        state.apply(observation(
            "b",
            1.1,
            ObservationKind::PeerSnapshot {
                peers: BTreeSet::from(["a".into()]),
            },
        ));
        assert_eq!(
            state.observed_edges()[&("a".into(), "b".into())],
            BTreeSet::from(["a".into(), "b".into()])
        );
    }

    #[test]
    fn staleness_is_explicit() {
        let mut state = NetworkState::new(manifest());
        state.apply(observation(
            "a",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "b",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "a",
            1.0,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.tick(7.0);
        assert_eq!(state.nodes["a"].transport, TransportState::Stale);
    }

    #[test]
    fn peer_animation_starts_are_scheduled_per_receiver() {
        let mut state = NetworkState::new(manifest());
        for sender in ["b", "b"] {
            state.apply(observation(
                "a",
                1.0,
                ObservationKind::PeerMessageReceived {
                    sender_peer: sender.into(),
                    receiver_node: "a".into(),
                    message_type: "prepare".into(),
                    message_code: 1,
                    payload_size: 0,
                    payload_hash: "h".into(),
                    height: None,
                    round: None,
                    decoding: "decoded".into(),
                },
            ));
        }
        let starts: Vec<_> = state.animations.iter().map(|a| a.started_at).collect();
        assert_eq!(starts.len(), 2);
        assert!(starts[1] - starts[0] >= 0.099);
    }

    #[test]
    fn tracks_latest_observed_proposer_from_proposal() {
        let mut state = NetworkState::new(manifest());
        state.apply(observation(
            "a",
            1.0,
            ObservationKind::PeerMessageReceived {
                sender_peer: "b".into(),
                receiver_node: "a".into(),
                message_type: "Proposal".into(),
                message_code: 1,
                payload_size: 0,
                payload_hash: "h".into(),
                height: None,
                round: None,
                decoding: "decoded".into(),
            },
        ));
        assert_eq!(state.latest_observed_proposer.as_deref(), Some("b"));
    }

    #[test]
    fn block_acceptance_does_not_erase_known_transaction_count() {
        let mut state = NetworkState::new(manifest());
        state.apply(observation(
            "a",
            1.0,
            ObservationKind::CanonicalBlock {
                number: 4,
                hash: "0xblock".into(),
                transaction_count: 2,
            },
        ));
        state.apply(observation(
            "a",
            1.1,
            ObservationKind::BlockAccepted {
                number: 4,
                hash: "0xblock".into(),
                transaction_count: 0,
            },
        ));
        assert_eq!(state.latest_block, Some((4, "0xblock".into(), 2)));
    }

    #[test]
    fn local_observations_never_create_peer_animations() {
        let mut state = NetworkState::new(manifest());
        state.apply(observation(
            "a",
            1.0,
            ObservationKind::CanonicalBlock {
                number: 7,
                hash: "0xblock".into(),
                transaction_count: 1,
            },
        ));
        state.apply(observation(
            "a",
            1.1,
            ObservationKind::PendingTransactionObserved {
                hash: "0xtx".into(),
            },
        ));
        assert!(state.animations.iter().all(|a| a.peer.is_none()));
        assert!(
            state
                .animations
                .iter()
                .any(|a| matches!(a.kind, AnimationKind::LocalBlock))
        );
        assert!(
            state
                .animations
                .iter()
                .any(|a| matches!(a.kind, AnimationKind::LocalTx))
        );
    }

    #[test]
    fn pending_transactions_are_deduplicated_by_hash() {
        let mut state = NetworkState::new(manifest());
        state.apply(observation(
            "a",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "b",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        let kind = ObservationKind::PendingTransactionObserved {
            hash: "0x01".into(),
        };
        state.apply(observation("a", 1.0, kind.clone()));
        state.apply(observation("a", 1.1, kind));
        assert_eq!(state.nodes["a"].pending_seen.len(), 1);
    }
    #[test]
    fn validator_snapshots_merge_without_clearing_each_other() {
        let mut state = NetworkState::new(manifest());
        state.apply(observation(
            "a",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "b",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "a",
            1.0,
            ObservationKind::ValidatorSet {
                current: Some(BTreeSet::from(["0xcurrent".into()])),
                pending: None,
            },
        ));
        state.apply(observation(
            "a",
            2.0,
            ObservationKind::ValidatorSet {
                current: None,
                pending: Some(BTreeSet::from(["0xpending".into()])),
            },
        ));
        assert_eq!(
            state.current_validators,
            BTreeSet::from(["0xcurrent".into()])
        );
        assert_eq!(
            state.pending_validators,
            BTreeSet::from(["0xpending".into()])
        );
    }

    #[test]
    fn stale_observers_and_fresh_omissions_remove_edges() {
        let mut state = NetworkState::new(manifest());
        state.apply(observation(
            "a",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "b",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "a",
            1.0,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "a",
            1.0,
            ObservationKind::PeerSnapshot {
                peers: BTreeSet::from(["b".into()]),
            },
        ));
        assert_eq!(state.observed_edges().len(), 1);
        state.tick(7.0);
        assert!(state.observed_edges().is_empty());

        state.apply(observation(
            "a",
            8.0,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "a",
            8.0,
            ObservationKind::PeerSnapshot {
                peers: BTreeSet::new(),
            },
        ));
        assert!(state.observed_edges().is_empty());
    }

    #[test]
    fn transport_errors_do_not_refresh_success_timestamp() {
        let mut state = NetworkState::new(manifest());
        state.apply(observation(
            "a",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "b",
            0.9,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "a",
            1.0,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                detail: None,
            },
        ));
        state.apply(observation(
            "a",
            4.0,
            ObservationKind::TransportIssue {
                detail: "poll failed".into(),
            },
        ));
        state.tick(7.0);
        assert_eq!(state.nodes["a"].transport, TransportState::Stale);
    }
}
