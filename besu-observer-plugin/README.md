# Besu observer plugin

A read-only observer pinned to Hyperledger Besu plugin API `26.7.0`. It emits block, reorg, transaction-pool, sync, peer connection, and incoming QBFT P2P observations to the Rust collector.

## Build and install

Requires JDK 25, matching the Besu 26.7.0 distribution.

```bash
cd besu-observer-plugin
./build-plugin.sh

# Or, with an already extracted exact release:
BESU_HOME=/path/to/besu-26.7.0 gradle clean test jar

cp build/libs/besu-observer-plugin-0.1.0.jar /path/to/besu/plugins/
```

Besu discovers the plugin through Java `ServiceLoader`. Every observed Besu node needs its own copy and these environment variables:

- `BESU_OBSERVER_NODE` (or existing `SERVICE_NAME`): stable logical node name
- `BESU_OBSERVER_COLLECTOR_URL` (default `http://collector:9080/api/v1/observations`)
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

The bundled Jackson classes make the plugin JAR self-contained. Keep the collector on a trusted private network; the plugin does not send credentials or read private keys.

## References

- [besu plugins tutorial : detect privately build transactions](https://docs.besu-eth.org/plugins/tutorials/detect-privately-built-transactions)
