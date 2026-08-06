use crate::domain::*;
use ewebsock::{Options, WsEvent, WsMessage, WsReceiver, WsSender};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

const POLL_SECONDS: f64 = 2.0;
const MAX_MESSAGES_PER_FRAME: usize = 128;
const BACKOFF_SECONDS: [f64; 6] = [0.5, 1.0, 2.0, 4.0, 8.0, 15.0];

#[derive(Clone, Copy)]
enum Subscription {
    Heads,
    Pending,
    Dropped,
}

#[derive(Clone, Copy)]
enum RequestKind {
    Subscribe(Subscription),
    NodeInfo,
    HeadSnapshot,
    Peers,
    ValidatorsCurrent,
    ValidatorsPending,
    Block(u64),
    SignerMetrics(u64),
}

#[derive(Default)]
struct Reconciliation {
    node_info: bool,
    peers: bool,
    head: bool,
    current_validators: bool,
    pending_validators: bool,
}

impl Reconciliation {
    fn ready(&self, is_rpcnode: bool) -> bool {
        self.node_info
            && self.peers
            && self.head
            && (!is_rpcnode || (self.current_validators && self.pending_validators))
    }
}

pub struct RpcFleet {
    clients: Vec<NodeClient>,
}

impl RpcFleet {
    pub fn new(manifest: &NetworkManifest) -> Self {
        let peer_aliases = manifest
            .nodes
            .iter()
            .filter_map(|node| {
                node.enode_id
                    .as_deref()
                    .and_then(normalize_enode_id)
                    .map(|enode_id| (enode_id.to_ascii_lowercase(), node.id.clone()))
            })
            .collect::<HashMap<_, _>>();
        Self {
            clients: manifest
                .nodes
                .iter()
                .cloned()
                .map(|node| NodeClient::new(node, peer_aliases.clone()))
                .collect(),
        }
    }

    pub fn tick(&mut self, now: f64) -> Vec<Observation> {
        let mut output = Vec::new();
        for client in &mut self.clients {
            client.tick(now, &mut output);
        }
        output
    }

    pub fn reconnect_all(&mut self, now: f64) {
        for client in &mut self.clients {
            client.disconnect(now);
        }
    }
}

struct NodeClient {
    definition: NodeDefinition,
    sender: Option<WsSender>,
    receiver: Option<WsReceiver>,
    request_id: u64,
    pending: HashMap<u64, RequestKind>,
    subscriptions: HashMap<String, Subscription>,
    peer_aliases: HashMap<String, NodeId>,
    last_poll: f64,
    retry_at: f64,
    attempts: usize,
    phase: TransportState,
    reconciliation: Reconciliation,
}

impl NodeClient {
    fn new(definition: NodeDefinition, peer_aliases: HashMap<String, NodeId>) -> Self {
        Self {
            definition,
            sender: None,
            receiver: None,
            request_id: 0,
            pending: HashMap::new(),
            subscriptions: HashMap::new(),
            peer_aliases,
            last_poll: f64::NEG_INFINITY,
            retry_at: 0.0,
            attempts: 0,
            phase: TransportState::Disconnected,
            reconciliation: Reconciliation::default(),
        }
    }

    fn tick(&mut self, now: f64, output: &mut Vec<Observation>) {
        if self.receiver.is_none() && now >= self.retry_at {
            self.connect(now, output);
        }
        for _ in 0..MAX_MESSAGES_PER_FRAME {
            let event = self.receiver.as_ref().and_then(WsReceiver::try_recv);
            let Some(event) = event else { break };
            match event {
                WsEvent::Opened => {
                    self.attempts = 0;
                    self.reconciliation = Reconciliation::default();
                    output.push(self.transition(now, TransportState::Subscribing, None));
                    self.subscribe(Subscription::Heads, "newHeads");
                    self.subscribe(Subscription::Pending, "newPendingTransactions");
                    self.subscribe(Subscription::Dropped, "droppedPendingTransactions");
                    self.reconcile();
                }
                WsEvent::Message(WsMessage::Text(text)) => self.handle_message(now, &text, output),
                WsEvent::Message(_) => {}
                WsEvent::Error(error) => {
                    output.push(self.transition(now, TransportState::Disconnected, Some(error)));
                    self.disconnect(now);
                    break;
                }
                WsEvent::Closed => {
                    output.push(self.status(
                        now,
                        TransportState::Disconnected,
                        Some("connection closed".into()),
                    ));
                    self.disconnect(now);
                    break;
                }
            }
        }
        if self.sender.is_some() && now - self.last_poll >= POLL_SECONDS {
            self.last_poll = now;
            self.request(RequestKind::Peers, "admin_peers", json!([]));
        }
    }

    fn connect(&mut self, now: f64, output: &mut Vec<Observation>) {
        output.push(self.transition(now, TransportState::Connecting, None));
        match ewebsock::connect(self.definition.ws_url.clone(), Options::default()) {
            Ok((sender, receiver)) => {
                self.sender = Some(sender);
                self.receiver = Some(receiver);
            }
            Err(error) => {
                output.push(self.transition(now, TransportState::Disconnected, Some(error)));
                self.schedule_retry(now);
            }
        }
    }

    fn disconnect(&mut self, now: f64) {
        self.phase = TransportState::Disconnected;
        self.sender = None;
        self.receiver = None;
        self.pending.clear();
        self.subscriptions.clear();
        self.schedule_retry(now);
    }

    fn schedule_retry(&mut self, now: f64) {
        let index = self.attempts.min(BACKOFF_SECONDS.len() - 1);
        let hash = self.definition.id.bytes().fold(0_u32, |acc, byte| {
            acc.wrapping_mul(31).wrapping_add(byte as u32)
        });
        let jitter = 0.8 + (hash % 401) as f64 / 1_000.0;
        self.retry_at = now + BACKOFF_SECONDS[index] * jitter;
        self.attempts = self.attempts.saturating_add(1);
    }

    fn subscribe(&mut self, subscription: Subscription, name: &str) {
        self.request(
            RequestKind::Subscribe(subscription),
            "eth_subscribe",
            json!([name]),
        );
    }

    fn reconcile(&mut self) {
        self.request(RequestKind::NodeInfo, "admin_nodeInfo", json!([]));
        self.request(RequestKind::Peers, "admin_peers", json!([]));
        self.request(
            RequestKind::HeadSnapshot,
            "eth_getBlockByNumber",
            json!(["latest", false]),
        );
        if self.is_rpcnode() {
            self.request(
                RequestKind::ValidatorsCurrent,
                "qbft_getValidatorsByBlockNumber",
                json!(["latest"]),
            );
            self.request(
                RequestKind::ValidatorsPending,
                "qbft_getValidatorsByBlockNumber",
                json!(["pending"]),
            );
        }
    }

    fn request(&mut self, kind: RequestKind, method: &str, params: Value) {
        self.request_id += 1;
        let id = self.request_id;
        let payload = json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params});
        if let Some(sender) = self.sender.as_mut() {
            sender.send(WsMessage::Text(payload.to_string()));
            self.pending.insert(id, kind);
        }
    }

    fn handle_message(&mut self, now: f64, text: &str, output: &mut Vec<Observation>) {
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return;
        };
        if let Some(id) = value.get("id").and_then(Value::as_u64) {
            let Some(kind) = self.pending.remove(&id) else {
                return;
            };
            if let Some(error) = value.get("error") {
                output.push(self.observation(
                    now,
                    None,
                    ObservationKind::TransportIssue {
                        detail: format!("RPC error: {error}"),
                    },
                ));
            } else {
                self.handle_response(
                    now,
                    kind,
                    value.get("result").unwrap_or(&Value::Null),
                    output,
                );
            }
            return;
        }
        let Some(params) = value.get("params") else {
            return;
        };
        let Some(subscription_id) = params.get("subscription").and_then(Value::as_str) else {
            return;
        };
        let Some(subscription) = self.subscriptions.get(subscription_id).copied() else {
            return;
        };
        let result = params.get("result").unwrap_or(&Value::Null);
        match subscription {
            Subscription::Heads => {
                let Some(number) = result.get("number").and_then(parse_hex_u64) else {
                    return;
                };
                let hash = result
                    .get("hash")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                output.push(self.observation(
                    now,
                    result.get("timestamp").and_then(parse_hex_u64),
                    ObservationKind::HeadObserved {
                        number,
                        hash: hash.clone(),
                    },
                ));
                if self.is_rpcnode() {
                    self.request(
                        RequestKind::Block(number),
                        "eth_getBlockByHash",
                        json!([hash, true]),
                    );
                    self.request(
                        RequestKind::SignerMetrics(number),
                        "qbft_getSignerMetrics",
                        // Besu's method treats the end block as exclusive and
                        // rejects a range ending at the current head when the
                        // start is that same block (INVALID_BLOCK_NUMBER_PARAMS).
                        // Omitting both parameters uses Besu's documented
                        // rolling range and remains valid at every head.
                        signer_metrics_params(),
                    );
                    self.request(
                        RequestKind::ValidatorsCurrent,
                        "qbft_getValidatorsByBlockNumber",
                        json!(["latest"]),
                    );
                    self.request(
                        RequestKind::ValidatorsPending,
                        "qbft_getValidatorsByBlockNumber",
                        json!(["pending"]),
                    );
                }
            }
            Subscription::Pending => {
                if let Some(hash) = result.as_str() {
                    output.push(self.observation(
                        now,
                        None,
                        ObservationKind::PendingTransactionObserved { hash: hash.into() },
                    ));
                }
            }
            Subscription::Dropped => {
                if let Some(hash) = result.as_str() {
                    output.push(self.observation(
                        now,
                        None,
                        ObservationKind::DroppedTransactionObserved { hash: hash.into() },
                    ));
                }
            }
        }
    }

    fn handle_response(
        &mut self,
        now: f64,
        kind: RequestKind,
        result: &Value,
        output: &mut Vec<Observation>,
    ) {
        match kind {
            RequestKind::Subscribe(subscription) => {
                if let Some(id) = result.as_str() {
                    self.subscriptions.insert(id.into(), subscription);
                }
                if self.subscriptions.len() == 3 && self.phase == TransportState::Subscribing {
                    output.push(self.transition(now, TransportState::Reconciling, None));
                }
                self.maybe_live(now, output);
            }
            RequestKind::NodeInfo => {
                if result.is_object() {
                    self.reconciliation.node_info = true;
                    self.maybe_live(now, output);
                }
            }
            RequestKind::HeadSnapshot => {
                if let (Some(number), Some(hash)) = (
                    result.get("number").and_then(parse_hex_u64),
                    result.get("hash").and_then(Value::as_str),
                ) {
                    output.push(self.observation(
                        now,
                        result.get("timestamp").and_then(parse_hex_u64),
                        ObservationKind::HeadObserved {
                            number,
                            hash: hash.to_owned(),
                        },
                    ));
                    self.reconciliation.head = true;
                    self.maybe_live(now, output);
                }
            }
            RequestKind::Peers => {
                let Some(peer_values) = result.as_array() else {
                    return;
                };
                let peers = peer_values
                    .iter()
                    .filter_map(|peer| {
                        let raw = peer
                            .get("id")
                            .or_else(|| peer.get("enode"))
                            .and_then(Value::as_str)?;
                        self.peer_aliases
                            .get(&normalize_enode_id(raw)?.to_ascii_lowercase())
                            .cloned()
                    })
                    .collect();
                output.push(self.observation(now, None, ObservationKind::PeerSnapshot { peers }));
                self.reconciliation.peers = true;
                self.maybe_live(now, output);
            }
            RequestKind::ValidatorsCurrent | RequestKind::ValidatorsPending => {
                let Some(validator_values) = result.as_array() else {
                    return;
                };
                let values = validator_values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<BTreeSet<_>>();
                let (current, pending) = if matches!(kind, RequestKind::ValidatorsCurrent) {
                    self.reconciliation.current_validators = true;
                    (Some(values), None)
                } else {
                    self.reconciliation.pending_validators = true;
                    (None, Some(values))
                };
                output.push(self.observation(
                    now,
                    None,
                    ObservationKind::ValidatorSet { current, pending },
                ));
                self.maybe_live(now, output);
            }
            RequestKind::Block(number) => {
                let hash = result
                    .get("hash")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let transaction_count = result
                    .get("transactions")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                output.push(self.observation(
                    now,
                    result.get("timestamp").and_then(parse_hex_u64),
                    ObservationKind::CanonicalBlock {
                        number,
                        hash,
                        transaction_count,
                    },
                ));
                output.push(self.observation(
                    now,
                    None,
                    ObservationKind::CompletedRound {
                        block_number: number,
                        round: decode_qbft_round(result),
                    },
                ));
            }
            RequestKind::SignerMetrics(block_number) => {
                let signers = result
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.get("address").and_then(Value::as_str))
                    .map(str::to_owned)
                    .collect();
                output.push(self.observation(
                    now,
                    None,
                    ObservationKind::SignerMetrics {
                        block_number,
                        signers,
                    },
                ));
            }
        }
    }

    fn is_rpcnode(&self) -> bool {
        // Node identity is generated dynamically (rpcnode1, rpcnode2, ...).
        // Use the manifest role instead of relying on one legacy ID.
        self.definition.role == NodeRole::Rpc
    }

    fn maybe_live(&mut self, now: f64, output: &mut Vec<Observation>) {
        if self.subscriptions.len() == 3
            && self.reconciliation.ready(self.is_rpcnode())
            && self.phase != TransportState::Live
        {
            output.push(self.transition(now, TransportState::Live, None));
        }
    }

    fn transition(
        &mut self,
        now: f64,
        state: TransportState,
        detail: Option<String>,
    ) -> Observation {
        self.phase = state;
        self.status(now, state, detail)
    }

    fn status(&self, now: f64, state: TransportState, detail: Option<String>) -> Observation {
        self.observation(
            now,
            None,
            ObservationKind::TransportStatus { state, detail },
        )
    }
    fn observation(
        &self,
        now: f64,
        source_timestamp: Option<u64>,
        kind: ObservationKind,
    ) -> Observation {
        Observation {
            observer_node: self.definition.id.clone(),
            browser_received_at: now,
            source_timestamp,
            provenance: Provenance::ObservedRpc,
            kind,
            plugin_boot_id: None,
            sequence: None,
        }
    }
}

fn signer_metrics_params() -> Value {
    // Besu's qbft_getSignerMetrics defaults to a valid rolling range. Passing
    // the current head as both bounds is rejected because the end is exclusive.
    json!([])
}

fn parse_hex_u64(value: &Value) -> Option<u64> {
    u64::from_str_radix(value.as_str()?.strip_prefix("0x")?, 16).ok()
}
fn normalize_enode_id(value: &str) -> Option<&str> {
    let value = value.strip_prefix("enode://").unwrap_or(value);
    let value = value.split('@').next()?;
    let value = value.strip_prefix("0x").unwrap_or(value);
    (!value.is_empty()).then_some(value)
}

fn decode_qbft_round(_block: &Value) -> Option<u64> {
    // Version-sensitive. Do not infer a round until pinned Besu fixtures prove the decoder.
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signer_metrics_uses_besu_default_range() {
        assert_eq!(signer_metrics_params(), json!([]));
    }

    #[test]
    fn parses_quantity() {
        assert_eq!(parse_hex_u64(&json!("0x2a")), Some(42));
    }
    #[test]
    fn rejects_decimal_quantity() {
        assert_eq!(parse_hex_u64(&json!("42")), None);
    }
    #[test]
    fn normalizes_enode_identifier() {
        assert_eq!(
            normalize_enode_id("enode://0xabc@validator1:30303"),
            Some("abc")
        );
    }

    #[test]
    fn manifest_enode_resolves_to_service_name() {
        let manifest = NetworkManifest {
            chain_id: 1,
            nodes: vec![NodeDefinition {
                id: "validator1".into(),
                display_name: "validator1".into(),
                role: NodeRole::Validator,
                validator_address: None,
                enode_id: Some("0xabc".into()),
                rpc_url: "http://localhost:18545".into(),
                ws_url: "ws://localhost:18546".into(),
            }],
        };
        let fleet = RpcFleet::new(&manifest);
        assert_eq!(
            fleet.clients[0].peer_aliases.get("abc"),
            Some(&"validator1".into())
        );
    }
    #[test]
    fn completed_round_is_never_guessed() {
        assert_eq!(decode_qbft_round(&json!({"extraData":"0xdead"})), None);
    }
    fn client(id: &str, role: NodeRole) -> NodeClient {
        NodeClient::new(
            NodeDefinition {
                id: id.into(),
                display_name: id.into(),
                role,
                validator_address: None,
                enode_id: None,
                rpc_url: format!("http://localhost/{id}"),
                ws_url: format!("ws://localhost/{id}"),
            },
            HashMap::new(),
        )
    }

    #[test]
    fn subscriptions_alone_only_reach_reconciling() {
        let mut client = client("validator1", NodeRole::Validator);
        client.phase = TransportState::Subscribing;
        let mut output = Vec::new();
        client.handle_response(
            1.0,
            RequestKind::Subscribe(Subscription::Heads),
            &json!("heads"),
            &mut output,
        );
        client.handle_response(
            1.0,
            RequestKind::Subscribe(Subscription::Pending),
            &json!("pending"),
            &mut output,
        );
        client.handle_response(
            1.0,
            RequestKind::Subscribe(Subscription::Dropped),
            &json!("dropped"),
            &mut output,
        );
        assert_eq!(client.phase, TransportState::Reconciling);
        assert!(!output.iter().any(|event| matches!(
            event.kind,
            ObservationKind::TransportStatus {
                state: TransportState::Live,
                ..
            }
        )));

        client.reconciliation.node_info = true;
        client.reconciliation.peers = true;
        client.reconciliation.head = true;
        client.maybe_live(2.0, &mut output);
        assert_eq!(client.phase, TransportState::Live);
    }

    #[test]
    fn rpcnode_requires_validator_snapshots_and_owns_global_queries() {
        let rpcnode = client("rpcnode", NodeRole::Rpc);
        let validator = client("validator1", NodeRole::Validator);
        let base = Reconciliation {
            node_info: true,
            peers: true,
            head: true,
            ..Default::default()
        };
        assert!(!base.ready(rpcnode.is_rpcnode()));
        assert!(base.ready(validator.is_rpcnode()));
        assert!(rpcnode.is_rpcnode());
        assert!(!validator.is_rpcnode());
    }

    #[test]
    fn every_manifest_rpc_role_owns_global_queries() {
        for id in ["rpcnode1", "rpcnode2", "gateway-rpc"] {
            assert!(client(id, NodeRole::Rpc).is_rpcnode());
        }
    }
}
