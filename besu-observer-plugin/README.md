# Besu observer plugin

A read-only observer for the Hyperledger Besu plugin API. It emits block, reorg, transaction-pool, sync, peer connection, and incoming QBFT P2P observations to the Rust collector.

The Besu API version it compiles against and the plugin's own version come from `[versions]` in the repository's [`besu-net.toml`](../besu-net.toml). They are not declared in Java source or in `build.gradle`: Gradle receives them as `-PbesuVersion` / `-PpluginVersion`, writes them into a `version.properties` resource, and `BuildInfo` reads that at runtime. `gradle.properties` mirrors the same values so a standalone build works, and `besu-net check` fails if the two drift apart.

## Build and install

Requires a JDK 25 build. Gradle itself is not required — the repository ships a wrapper.

Preferred, from the repository root:

```bash
./setup.sh plugin build     # .\setup.ps1 plugin build on Windows
```

Or directly:

```bash
cd besu-observer-plugin
./gradlew clean test jar    # .\gradlew.bat on Windows

cp build/libs/besu-observer-plugin-*.jar /path/to/besu/plugins/
```

`./setup.sh up --observer` builds the JAR automatically when it is missing and mounts it into every Besu container, so the manual copy is only needed for an external Besu installation.

Besu discovers the plugin through Java `ServiceLoader`. Every observed Besu node needs its own copy and these environment variables:

- `BESU_OBSERVER_NODE` (or existing `SERVICE_NAME`): stable logical node name
- `BESU_OBSERVER_COLLECTOR_URL` (default `http://collector:9080/api/v1/observations`; generated Compose derives the port from `[ports].collector`)
- `BESU_OBSERVER_QUEUE_CAPACITY` (default `4096`)
- `BESU_OBSERVER_BATCH_SIZE` (default `100`)
- `BESU_OBSERVER_BATCH_INTERVAL_MS` (default `500`)
- `BESU_OBSERVER_REQUEST_TIMEOUT_MS` (default `3000`)

## Accuracy boundaries

- The P2P API reports incoming messages, so observations say “received from peer”; they are not a complete record of every send.
- The pinned `istanbul/100` codes identify Proposal (`0x12`), Prepare (`0x13`), Commit (`0x14`), and RoundChange (`0x15`).
- Height and round decoding is deliberately omitted because the codecs are internal Besu APIs. Events carry `height: null`, `round: null`, and `decoding: raw_only` rather than inferred values.
- The callback queue is bounded and non-blocking. Sequence gaps and periodic `observer_health.dropped_since_start` make overload visible.
- Public P2P subscriptions have no unsubscribe method in this API version. After plugin stop, guarded callbacks become no-ops.
- The observation envelope carries a schema version declared once in `[schema].observation` of `besu-net.toml`. `BuildInfoTest` here and `schema_version_matches_repository_settings` in the collector both assert against it, and both sides validate the shared fixture in `collector/contract-fixtures/`.

The bundled Jackson classes make the plugin JAR self-contained. Keep the collector on a trusted private network; the plugin does not send credentials or read private keys.

## References

- [besu plugins tutorial : detect privately build transactions](https://docs.besu-eth.org/plugins/tutorials/detect-privately-built-transactions)
