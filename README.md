# Besu QBFT Network Visualizer

An educational Hyperledger Besu QBFT network with a Rust/egui WebAssembly visualizer. The project lets you generate a local network with any practical number of validator and RPC nodes, inspect it through JSON-RPC/WebSocket, and optionally observe received peer messages through a collector.

This is a learning and visualization tool. It is not a production network monitor: observations are bounded, local, and sometimes incomplete.

![init-demo.gif](./static/demo/init-demo.png)

## How the pieces fit

```text
Besu validators + RPC nodes
          │
          ├── JSON-RPC / WebSocket
          │
          └── optional observer plugin → collector
                                             │
Browser → Caddy gateway :8080 → egui visualizer
```

Docker-internal traffic uses service names such as `validator1`, `rpcnode1`, and `collector`. The browser connects only to the Caddy gateway at `http://localhost:8080`.

## Quick start

### Prerequisites

Install:

- Docker Engine with the Compose plugin
- Besu `26.7.0` and make sure `besu` is on `PATH`
- OpenSSL
- Rust 1.96+, the `wasm32-unknown-unknown` target, and Trunk
- `jq` for convenient JSON output
- Node.js/npm only if you want to run the JavaScript dApp

From the repository root:

```bash
./setup.sh init
./setup.sh up
```

Open <http://localhost:8080>. Confirm the gateway and generated services:

```bash
curl http://localhost:8080/healthz
./setup.sh status
```

The default topology is four validators and one RPC node.

## Create a custom topology

The Rust `besu-net` CLI is the maintained setup path. `setup.sh` is a thin wrapper around it.

```bash
./setup.sh init --validators 5 --rpc-nodes 2
./setup.sh up
```

This generates real Besu validator keys/genesis, RPC keys, service-name enodes, static peers, Compose, Caddy routes, Prometheus targets, and `config/network-manifest.json`.

The generated gateway serves the already-built visualizer bundle from `visualizer/dist/`. If you are changing the visualizer UI itself, rebuild that bundle with Trunk before restarting the network:

```bash
cd visualizer
trunk build --release
cd ..
```

Useful commands:

```bash
./setup.sh check                 # validate generated files
./setup.sh status                # show Compose status
./setup.sh ports                 # print generated RPC/WS routes
./setup.sh logs --service validator1 --follow
./setup.sh down                  # stop containers; preserve chain data
./setup.sh reset --validators 5 --rpc-nodes 2
./setup.sh destroy         # remove generated containers, keys, and chain state
```

`init` refuses to overwrite existing generated node data unless you use `--force`. Use `down`/`up` for a normal restart and `destroy`/`init` only when you want a new chain.

Generated runtime files are ignored by Git. The original shell implementation is preserved byte-for-byte at [`scripts/setup-legacy.sh`](scripts/setup-legacy.sh) as a recovery fallback for the historical four-validator/one-RPC setup.

### Static files versus generated deployments

`compose.yaml`, `compose.observer.yaml`, `config/besu/config.toml`, and `prometheus/prometheus.yml` are intentionally retained as legacy, fixed-topology examples. They contain validator1–validator4/rpcnode names and are not the source of truth for a custom network. Do not start them directly when using dynamic node counts. The supported path is `./setup.sh init` followed by `./setup.sh up`, which creates the ignored `compose.generated.yaml`, observer overlay, runtime Besu configuration, manifest, and Prometheus targets. Use `./setup.sh render --force` only to regenerate the same topology; changing counts or subnet requires `destroy` first.

After changing the topology, restart the generated gateway so `/network-manifest.json` reflects the newly generated manifest; never commit that generated file.

## Verify the network

The generated manifest gives every node same-origin gateway paths. For the default topology, use the first RPC node:

```bash
RPC=http://localhost:8080/rpc/rpcnode1
curl -sS -X POST "$RPC" -H 'content-type: application/json' \
  --data '{"jsonrpc":"2.0","method":"eth_chainId","params":[],"id":1}' | jq
curl -sS -X POST "$RPC" -H 'content-type: application/json' \
  --data '{"jsonrpc":"2.0","method":"eth_blockNumber","params":[],"id":1}' | jq
curl -sS -X POST "$RPC" -H 'content-type: application/json' \
  --data '{"jsonrpc":"2.0","method":"qbft_getValidatorsByBlockNumber","params":["latest"],"id":1}' | jq
curl -sS -X POST "$RPC" -H 'content-type: application/json' \
  --data '{"jsonrpc":"2.0","method":"net_peerCount","params":[],"id":1}' | jq
```

Generated routes follow this pattern:

- RPC: `/rpc/<service>`
- WebSocket: `/ws/<service>`
- Observer snapshot: `/collector/api/v1/snapshot`
- Gateway health: `/healthz`

RPC nodes receive distinct loopback ports in generated Compose: HTTP `8545`, `8555`, `8565`, and so on; WebSocket `8546`, `8556`, `8566`, and so on. The gateway also exposes `/rpc/<service>` and `/ws/<service>` routes. The first RPC node can be used by MetaMask with chain ID `1337` at `http://127.0.0.1:8545`. Generated RPC CORS accepts local development and browser-extension origins.

## Optional observer mode

The observer plugin reports node-local events and received peer messages to the Rust collector. It does not claim that an incoming peer is the global sender or QBFT proposer.

Observer startup builds the plugin automatically when the JAR is missing:

```bash
./setup.sh up --observer
```

Inspect the stream through the gateway:

```bash
curl -sS http://localhost:8080/collector/api/v1/snapshot | jq
```

The visualizer uses the observer stream when available and falls back to direct RPC. Proposal/prepare/commit wires mean “received from peer”; local block and transaction events are not drawn as invented peer arrows. Raw-only payloads may omit height, round, or artifact hashes.

## Sending a transaction

The JavaScript example uses the generated first RPC route:

```bash
cd javascript-app
npm ci
npm run compile
BESU_RPC_URL=http://localhost:8080/rpc/rpcnode1 npm run deploy:besu
```

The Java example is under `java-dapp/` and requires JDK 17+ and Maven.

## Stop, reset, and troubleshooting

Normal stop, preserving chain data:

```bash
./setup.sh down
```

Full reset, deleting generated keys and chain state. This also removes Docker-owned database files through a short-lived root container:

```bash
./setup.sh destroy
./setup.sh init --validators 4 --rpc-nodes 1
./setup.sh up
```

If Docker reports that a network is still in use, stop the generated observer profile too:

```bash
./setup.sh down --observer
```

Then inspect:

```bash
docker network ls
docker compose -f compose.generated.yaml -f compose.observer.generated.yaml --profile observer ps
```

Do not use `--volumes` unless you intentionally want Docker volumes removed.

## Development and component docs

Rebuild the visualizer bundle after UI changes:

```bash
cd visualizer
cargo test --target x86_64-unknown-linux-gnu
trunk build --release
trunk serve --port 8081
```

Open <http://localhost:8081>; it still expects the gateway at `localhost:8080`. This is a visualizer development loop, not a prerequisite for starting the generated Besu network itself.

Component-specific instructions:

- [`besu-observer-plugin/README.md`](besu-observer-plugin/README.md)
- [`collector/README.md`](collector/README.md)
- [`visualizer/README.md`](visualizer/README.md)
- [`javascript-app/README.md`](javascript-app/README.md)
- [`java-dapp/README.md`](java-dapp/README.md)
- [`prometheus/README.md`](prometheus/README.md)
- [`quorum-explorer/README.md`](quorum-explorer/README.md)

## Accuracy and limitations

- Peer topology is sampled state from individual nodes.
- P2P callbacks are received-side observations, not complete outbound traces.
- The public plugin API does not expose an authoritative signed QBFT proposer hook.
- The UI does not infer a proposer from a relay peer.
- History and collector storage are bounded in memory.
- Authentication, TLS, durable replay, and production operational safeguards are deferred.

## References

- [Besu QBFT tutorial](https://docs.besu-eth.org/private-networks/tutorials/qbft)
- [Besu private networks](https://docs.besu-eth.org/private-networks)
- [Besu plugin API](https://docs.besu-eth.org/plugins)
- [Trunk](https://trunkrs.dev/)
