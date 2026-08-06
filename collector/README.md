# Besu observation collector

An in-memory, read-only gateway for versioned observations emitted by the Besu observer plugin.

```bash
cargo run --manifest-path collector/Cargo.toml
```

When run directly, it listens on `127.0.0.1:9080` by default. In Compose, bind with `COLLECTOR_LISTEN_ADDR=0.0.0.0:9080`; plugins reach it through the service endpoint `http://collector:9080`, never a container IP. In the generated observer profile, the browser reaches it through Caddy at `/collector/`.

Endpoints:

- `POST /api/v1/observations` with `{ "observations": [...] }`
- `GET /api/v1/snapshot`
- `GET /api/v1/stream` (WebSocket)

The collector assigns `collector_received_at`, deduplicates by `(observer_node, plugin_boot_id, sequence)`, and bounds both history and deduplication memory. A WebSocket `stream_gap` message means the client fell behind and must fetch a fresh snapshot.

Configuration:

- `COLLECTOR_HISTORY_CAPACITY` (default `10000`)
- `COLLECTOR_DEDUPE_CAPACITY` (default `50000`)
- `COLLECTOR_MAX_BATCH_SIZE` (default `500`)
- `RUST_LOG` (default `info`)

This MVP is intended for a trusted local network. Put authentication, TLS, request-size limits, and an explicit origin policy in front of it before any public deployment.
