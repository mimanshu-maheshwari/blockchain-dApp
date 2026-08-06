use axum::{
    Json, Router,
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};
use tokio::sync::{Mutex, broadcast};
use tower_http::cors::CorsLayer;
use uuid::Uuid;

/// Observation wire contract shared with the Besu observer plugin and the
/// visualizer. This is a protocol version, not configuration: bump it only when
/// the observation payload shape changes, and update all three implementations
/// together. It is mirrored in the repository's `besu-net.toml` under
/// `[schema].observation`, which `schema_version_matches_repository_settings`
/// enforces.
pub const SCHEMA_VERSION: u16 = 2;
const DEFAULT_HISTORY_CAPACITY: usize = 10_000;
const DEFAULT_DEDUPE_CAPACITY: usize = 50_000;
const DEFAULT_MAX_BATCH_SIZE: usize = 500;
const STREAM_CAPACITY: usize = 1_024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ObservationEnvelope {
    pub schema_version: u16,
    pub observer_node: String,
    pub plugin_boot_id: Uuid,
    pub sequence: u64,
    pub observed_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collector_received_at: Option<DateTime<Utc>>,
    pub besu_version: String,
    pub plugin_version: String,
    pub observation: Observation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Observation {
    PeerConnected {
        peer_id: String,
        enode: String,
        inbound: bool,
        remote_address: String,
        capabilities: Vec<Capability>,
    },
    PeerDisconnected {
        peer_id: String,
        enode: String,
        initiated_by_peer: bool,
        reason_code: String,
        reason: String,
    },
    PeerMessageReceived {
        sender_peer: String,
        receiver_node: String,
        capability: Capability,
        message_type: MessageType,
        message_code: u32,
        payload_size: usize,
        payload_hash: String,
        height: Option<u64>,
        round: Option<u64>,
        decoding: DecodeStatus,
    },
    EthMessageReceived {
        sender_peer: String,
        receiver_node: String,
        capability: Capability,
        message_type: String,
        message_code: u32,
        payload_size: usize,
        /// SHA-256 digest of the raw wire payload; never an artifact hash.
        payload_hash: String,
        artifact_hash: Option<String>,
        decoding: DecodeStatus,
    },
    BlockAdded {
        block_hash: String,
        parent_hash: String,
        number: u64,
        timestamp: u64,
        transaction_count: usize,
        event_type: String,
    },
    BlockAccepted {
        block_hash: String,
        parent_hash: String,
        number: u64,
        timestamp: u64,
        transaction_count: usize,
        event_type: String,
    },
    BlockMessageReceived {
        sender_peer: String,
        receiver_node: String,
        capability: Capability,
        message_type: String,
        message_code: u32,
        payload_size: usize,
        /// SHA-256 digest of the raw wire payload; block_hash is absent until
        /// the payload is decoded.
        payload_hash: String,
        block_hash: Option<String>,
        decoding: DecodeStatus,
    },
    BlockPropagated {
        block_hash: String,
        parent_hash: String,
        number: u64,
    },
    BlockReorg {
        block_hash: String,
        parent_hash: String,
        number: u64,
    },
    TransactionAdded {
        transaction_hash: String,
    },
    TransactionMessageReceived {
        sender_peer: String,
        receiver_node: String,
        capability: Capability,
        message_type: String,
        message_code: u32,
        payload_size: usize,
        /// SHA-256 digest of the raw wire payload; transaction_hashes is empty
        /// when the public plugin API did not decode transaction bodies.
        payload_hash: String,
        transaction_hashes: Vec<String>,
        decoding: DecodeStatus,
    },
    TransactionDropped {
        transaction_hash: String,
        reason: String,
    },
    SyncStatus {
        syncing: bool,
        current_block: Option<u64>,
        highest_block: Option<u64>,
    },
    ObserverHealth {
        queue_depth: usize,
        dropped_since_start: u64,
    },
    InitialSyncCompleted,

    InitialSyncRestarted,

    BadBlock {
        block_hash: String,
        parent_hash: String,
        number: u64,
        cause: String,
    },

    ContractLog {
        address: String,
        data: String,
        topics: Vec<String>,
        block_hash: String,
        block_number: u64,
        transaction_hash: String,
        transaction_index: u64,
        log_index: u64,
        removed: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Capability {
    pub name: String,
    pub version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MessageType {
    Proposal,
    Prepare,
    Commit,
    RoundChange,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DecodeStatus {
    RawOnly,
    Decoded,
}

#[derive(Debug, Deserialize)]
pub struct ObservationBatch {
    pub observations: Vec<ObservationEnvelope>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct IngestResponse {
    pub accepted: usize,
    pub duplicates: usize,
    pub history_len: usize,
    pub history_evictions: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub schema_version: u16,
    pub generated_at: DateTime<Utc>,
    pub observations: Vec<ObservationEnvelope>,
    pub stats: CollectorStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectorStats {
    pub accepted: u64,
    pub duplicates: u64,
    pub history_evictions: u64,
    pub history_capacity: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct CollectorConfig {
    pub history_capacity: usize,
    pub dedupe_capacity: usize,
    pub max_batch_size: usize,
}

impl Default for CollectorConfig {
    fn default() -> Self {
        Self {
            history_capacity: DEFAULT_HISTORY_CAPACITY,
            dedupe_capacity: DEFAULT_DEDUPE_CAPACITY,
            max_batch_size: DEFAULT_MAX_BATCH_SIZE,
        }
    }
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct ObservationKey {
    observer_node: String,
    plugin_boot_id: Uuid,
    sequence: u64,
}

#[derive(Debug)]
struct Store {
    history: VecDeque<ObservationEnvelope>,
    dedupe: HashSet<ObservationKey>,
    dedupe_order: VecDeque<ObservationKey>,
    stats: CollectorStats,
}

#[derive(Clone)]
pub struct AppState {
    store: Arc<Mutex<Store>>,
    stream: broadcast::Sender<ObservationEnvelope>,
    config: CollectorConfig,
}

impl AppState {
    pub fn new(config: CollectorConfig) -> Self {
        assert!(
            config.history_capacity > 0,
            "history_capacity must be positive"
        );
        assert!(
            config.dedupe_capacity > 0,
            "dedupe_capacity must be positive"
        );
        assert!(config.max_batch_size > 0, "max_batch_size must be positive");
        let (stream, _) = broadcast::channel(STREAM_CAPACITY);
        Self {
            store: Arc::new(Mutex::new(Store {
                history: VecDeque::with_capacity(config.history_capacity),
                dedupe: HashSet::with_capacity(config.dedupe_capacity),
                dedupe_order: VecDeque::with_capacity(config.dedupe_capacity),
                stats: CollectorStats {
                    accepted: 0,
                    duplicates: 0,
                    history_evictions: 0,
                    history_capacity: config.history_capacity,
                },
            })),
            stream,
            config,
        }
    }
}

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/observations", post(ingest))
        .route("/api/v1/snapshot", get(snapshot))
        .route("/api/v1/stream", get(stream))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

async fn ingest(
    State(state): State<AppState>,
    Json(batch): Json<ObservationBatch>,
) -> Result<Json<IngestResponse>, ApiError> {
    if batch.observations.is_empty() {
        return Err(ApiError::bad_request("observations must not be empty"));
    }
    if batch.observations.len() > state.config.max_batch_size {
        return Err(ApiError::payload_too_large(format!(
            "batch exceeds maximum of {} observations",
            state.config.max_batch_size
        )));
    }
    for item in &batch.observations {
        validate(item)?;
    }

    let received_at = Utc::now();
    let mut accepted_items = Vec::with_capacity(batch.observations.len());
    let (accepted, duplicates, history_len, history_evictions) = {
        let mut store = state.store.lock().await;
        let mut accepted = 0;
        let mut duplicates = 0;
        for mut item in batch.observations {
            let key = ObservationKey {
                observer_node: item.observer_node.clone(),
                plugin_boot_id: item.plugin_boot_id,
                sequence: item.sequence,
            };
            if store.dedupe.contains(&key) {
                duplicates += 1;
                store.stats.duplicates += 1;
                continue;
            }

            item.collector_received_at = Some(received_at);
            if store.history.len() == state.config.history_capacity {
                store.history.pop_front();
                store.stats.history_evictions += 1;
            }
            if store.dedupe.len() == state.config.dedupe_capacity
                && let Some(expired) = store.dedupe_order.pop_front()
            {
                store.dedupe.remove(&expired);
            }
            store.dedupe.insert(key.clone());
            store.dedupe_order.push_back(key);
            store.history.push_back(item.clone());
            store.stats.accepted += 1;
            accepted += 1;
            accepted_items.push(item);
        }
        (
            accepted,
            duplicates,
            store.history.len(),
            store.stats.history_evictions,
        )
    };

    for item in accepted_items {
        let _ = state.stream.send(item);
    }
    Ok(Json(IngestResponse {
        accepted,
        duplicates,
        history_len,
        history_evictions,
    }))
}

async fn snapshot(State(state): State<AppState>) -> Json<Snapshot> {
    let store = state.store.lock().await;
    Json(Snapshot {
        schema_version: SCHEMA_VERSION,
        generated_at: Utc::now(),
        observations: store.history.iter().cloned().collect(),
        stats: store.stats.clone(),
    })
}

async fn stream(State(state): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| stream_socket(socket, state.stream.subscribe()))
}

async fn stream_socket(socket: WebSocket, mut receiver: broadcast::Receiver<ObservationEnvelope>) {
    let (mut sender, mut incoming) = socket.split();
    loop {
        tokio::select! {
            received = receiver.recv() => match received {
                Ok(item) => match serde_json::to_string(&item) {
                    Ok(json) => {
                        if sender.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(error) => tracing::error!(%error, "failed to serialize observation"),
                },
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::warn!(skipped, "websocket client lagged; client must reconcile from snapshot");
                    let notice = serde_json::json!({
                        "type": "stream_gap",
                        "skipped": skipped,
                        "reconcile_from": "/api/v1/snapshot"
                    });
                    if sender.send(Message::Text(notice.to_string().into())).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            message = incoming.next() => match message {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            }
        }
    }
}

fn validate(item: &ObservationEnvelope) -> Result<(), ApiError> {
    if item.schema_version != SCHEMA_VERSION {
        return Err(ApiError::bad_request(format!(
            "unsupported schema_version {}; expected {SCHEMA_VERSION}",
            item.schema_version
        )));
    }
    if item.observer_node.trim().is_empty() || item.observer_node.len() > 128 {
        return Err(ApiError::bad_request(
            "observer_node must contain 1..=128 characters",
        ));
    }
    if item.besu_version.trim().is_empty() || item.plugin_version.trim().is_empty() {
        return Err(ApiError::bad_request("version fields must not be empty"));
    }
    if item.collector_received_at.is_some() {
        return Err(ApiError::bad_request(
            "collector_received_at is assigned by the collector and must be omitted",
        ));
    }
    if item.observed_at > Utc::now() + chrono::Duration::minutes(5) {
        return Err(ApiError::bad_request(
            "observed_at is too far in the future",
        ));
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
#[error("{message}")]
struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }

    fn payload_too_large(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::PAYLOAD_TOO_LARGE,
            message: message.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(serde_json::json!({ "error": self.message })),
        )
            .into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, header::CONTENT_TYPE},
    };
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    /// The observation schema is a contract shared with the Besu observer plugin
    /// and the visualizer. `besu-net.toml` records the agreed number so the
    /// three implementations cannot silently diverge.
    ///
    /// The file is read at compile time behind `cfg(test)`, so the collector's
    /// release build — which is produced from a Docker context that may not
    /// contain the file — is unaffected.
    #[test]
    fn schema_version_matches_repository_settings() {
        let settings = include_str!("../../besu-net.toml");
        let declared = settings
            .lines()
            .skip_while(|line| line.trim() != "[schema]")
            .find_map(|line| line.trim().strip_prefix("observation")?.trim().strip_prefix('=').map(str::trim))
            .and_then(|value| value.split('#').next())
            .and_then(|value| value.trim().parse::<u16>().ok())
            .expect("[schema].observation must be declared in besu-net.toml");
        assert_eq!(
            declared, SCHEMA_VERSION,
            "SCHEMA_VERSION has drifted from [schema].observation in besu-net.toml"
        );
    }

    /// Arbitrary wire samples. These are not the pinned versions — those live in
    /// besu-net.toml — they only have to be non-empty to pass validation.
    fn envelope(sequence: u64) -> ObservationEnvelope {
        ObservationEnvelope {
            schema_version: SCHEMA_VERSION,
            observer_node: "validator1".into(),
            plugin_boot_id: Uuid::nil(),
            sequence,
            observed_at: Utc::now(),
            collector_received_at: None,
            besu_version: "26.7.0".into(),
            plugin_version: "0.1.0".into(),
            observation: Observation::TransactionAdded {
                transaction_hash: "0x01".into(),
            },
        }
    }

    async fn post(router: &Router, items: Vec<ObservationEnvelope>) -> axum::response::Response {
        router
            .clone()
            .oneshot(
                Request::post("/api/v1/observations")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&serde_json::json!({"observations": items})).unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn accepts_and_deduplicates_observations() {
        let router = app(AppState::new(CollectorConfig::default()));
        let first = post(&router, vec![envelope(1)]).await;
        assert_eq!(first.status(), StatusCode::OK);
        let duplicate = post(&router, vec![envelope(1)]).await;
        let body = duplicate.into_body().collect().await.unwrap().to_bytes();
        let response: IngestResponse = serde_json::from_slice(&body).unwrap();
        assert_eq!(response.accepted, 0);
        assert_eq!(response.duplicates, 1);
    }

    #[tokio::test]
    async fn bounds_history_and_reports_evictions() {
        let router = app(AppState::new(CollectorConfig {
            history_capacity: 2,
            dedupe_capacity: 4,
            max_batch_size: 4,
        }));
        let response = post(&router, vec![envelope(1), envelope(2), envelope(3)]).await;
        assert_eq!(response.status(), StatusCode::OK);
        let response = router
            .clone()
            .oneshot(
                Request::get("/api/v1/snapshot")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let snapshot: Snapshot = serde_json::from_slice(&body).unwrap();
        assert_eq!(snapshot.observations.len(), 2);
        assert_eq!(snapshot.observations[0].sequence, 2);
        assert_eq!(snapshot.stats.history_evictions, 1);
    }

    #[tokio::test]
    async fn rejects_client_supplied_collector_timestamp() {
        let router = app(AppState::new(CollectorConfig::default()));
        let mut item = envelope(1);
        item.collector_received_at = Some(Utc::now());
        assert_eq!(
            post(&router, vec![item]).await.status(),
            StatusCode::BAD_REQUEST
        );
    }

    #[tokio::test]
    async fn rejects_unsupported_schema() {
        let router = app(AppState::new(CollectorConfig::default()));
        let mut item = envelope(1);
        item.schema_version = 99;
        assert_eq!(
            post(&router, vec![item]).await.status(),
            StatusCode::BAD_REQUEST
        );
    }

    #[tokio::test]
    async fn accepts_every_payload_in_the_shared_plugin_contract() {
        let fixture = include_str!("../contract-fixtures/plugin-observations-v2.json");
        let batch: ObservationBatch = serde_json::from_str(fixture).unwrap();
        assert_eq!(batch.observations.len(), 9);
        assert!(matches!(
            &batch.observations[2].observation,
            Observation::PeerMessageReceived {
                message_type: MessageType::Prepare,
                height: None,
                round: None,
                decoding: DecodeStatus::RawOnly,
                ..
            }
        ));

        let router = app(AppState::new(CollectorConfig::default()));
        let response = post(&router, batch.observations).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let response: IngestResponse = serde_json::from_slice(&body).unwrap();
        assert_eq!(response.accepted, 9);
        assert_eq!(response.duplicates, 0);
    }
    #[test]
    fn deserialize_block_propagated() {
        let json = r#"
    {
        "kind": "block_propagated",
        "block_hash": "0xabc",
        "parent_hash": "0xdef",
        "number": 19
    }
    "#;

        let observation: Observation = serde_json::from_str(json).unwrap();

        assert_eq!(
            observation,
            Observation::BlockPropagated {
                block_hash: "0xabc".to_owned(),
                parent_hash: "0xdef".to_owned(),
                number: 19,
            }
        );
    }

    #[test]
    fn deserialize_initial_sync_completed() {
        let observation: Observation =
            serde_json::from_str(r#"{"kind":"initial_sync_completed"}"#).unwrap();

        assert_eq!(observation, Observation::InitialSyncCompleted);
    }

    #[test]
    fn deserialize_bad_block() {
        let observation: Observation = serde_json::from_str(
            r#"{
            "kind": "bad_block",
            "block_hash": "0xabc",
            "parent_hash": "0xdef",
            "number": 42,
            "cause": "invalid header"
        }"#,
        )
        .unwrap();

        assert_eq!(
            observation,
            Observation::BadBlock {
                block_hash: "0xabc".to_owned(),
                parent_hash: "0xdef".to_owned(),
                number: 42,
                cause: "invalid header".to_owned(),
            }
        );
    }

    #[test]
    fn deserialize_contract_log() {
        let observation: Observation = serde_json::from_str(
            r#"{
            "kind": "contract_log",
            "address": "0x1234",
            "data": "0xabcd",
            "topics": ["0x01", "0x02"],
            "block_hash": "0xbeef",
            "block_number": 100,
            "transaction_hash": "0xcafe",
            "transaction_index": 2,
            "log_index": 3,
            "removed": false
        }"#,
        )
        .unwrap();

        assert_eq!(
            observation,
            Observation::ContractLog {
                address: "0x1234".to_owned(),
                data: "0xabcd".to_owned(),
                topics: vec!["0x01".to_owned(), "0x02".to_owned()],
                block_hash: "0xbeef".to_owned(),
                block_number: 100,
                transaction_hash: "0xcafe".to_owned(),
                transaction_index: 2,
                log_index: 3,
                removed: false,
            }
        );
    }
}
