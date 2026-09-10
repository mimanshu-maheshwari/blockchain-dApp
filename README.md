# Besu QBFT Network Visualizer

An educational Hyperledger Besu QBFT network with a Rust/egui WebAssembly visualizer. The project lets you generate a local network with any practical number of validator and RPC nodes, inspect it through JSON-RPC/WebSocket, and optionally observe received peer messages through a collector.

Runs on Windows, macOS, and Linux. All setup logic lives in the cross-platform `besu-net` Rust CLI; the `setup.*` scripts are thin wrappers around it.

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

## Prerequisites

| Tool | Required for | Notes |
| --- | --- | --- |
| Docker + Compose v2 | everything | Docker Desktop on Windows/macOS; Docker Engine plus the `docker-compose-plugin` package on Linux |
| Rust 1.96+ | the `besu-net` CLI | Install from [rustup.rs](https://rustup.rs) |
| Trunk + `wasm32-unknown-unknown` | rebuilding the visualizer | `rustup target add wasm32-unknown-unknown` then `cargo install --locked trunk` |
| A JDK 25 build | the optional observer plugin | Only needed for `--observer`. Gradle itself is not required: the repository ships a Gradle wrapper |

Besu itself does **not** need to be installed. Every Besu operation — key generation, genesis creation, address export — runs inside the pinned `hyperledger/besu` image, so the exact release used at runtime also performs setup. OpenSSL and `jq` are likewise not required by the tooling, though the verification snippets below pipe through `jq` when you have it.

Check your machine before starting:

```bash
./setup.sh doctor          # Linux/macOS
```

```powershell
.\setup.ps1 doctor         # Windows PowerShell
```

```bat
setup.cmd doctor           :: Windows cmd.exe
```

## Quick start

The three entrypoints are interchangeable — pick the one matching your shell. The rest of this document uses the `./setup.sh` form.

| Linux/macOS | PowerShell | cmd.exe |
| --- | --- | --- |
| `./setup.sh init` | `.\setup.ps1 init` | `setup.cmd init` |
| `./setup.sh up` | `.\setup.ps1 up` | `setup.cmd up` |

Open <http://localhost:8080>. Confirm the gateway and generated services:

```bash
curl http://localhost:8080/healthz
./setup.sh status
```

The default topology is four validators and one RPC node.

## Configuration

`besu-net.toml` at the repository root is the single source of truth for versions, images, ports, network names, and topology defaults. **Change the Besu version there and nowhere else** — it flows into the generated Compose file, the generated `.env`, the observer plugin's Gradle build, and the version the plugin reports at runtime.

```toml
[versions]
besu = "26.7.0"
plugin = "0.1.0"

[topology]
validators = 4
rpc_nodes = 1
chain_id = 1337
subnet = "172.16.239.0/24"

[ports]
gateway = 8080
rpc_base = 8545
rpc_stride = 10
```

Values resolve lowest-to-highest:

1. Built-in defaults compiled into the CLI (so a missing `besu-net.toml` still works)
2. `besu-net.toml`
3. `BESU_NET_*` environment variables — `BESU_NET_VERSIONS_BESU`, `BESU_NET_VALIDATORS`, `BESU_NET_PORTS_GATEWAY`, and so on
4. Command-line flags

`./setup.sh check` cross-checks the declared versions against `besu-observer-plugin/gradle.properties` and the generated manifest, and fails if any of them drift apart.

Running `init`, `render`, or `reset` writes a root `.env` derived from `besu-net.toml`, which `docker compose` interpolates from and which tooling that cannot read TOML (Gradle, Hardhat) can source. It is generated output — edit `besu-net.toml` instead.

## Create a custom topology

```bash
./setup.sh init --validators 5 --rpc-nodes 2
./setup.sh up
```

Any flag you omit falls through to `besu-net.toml`. This generates real Besu validator keys and genesis, RPC node keys, service-name enodes, static peers, the Compose file, Caddy routes, Prometheus targets, Grafana provisioning, and `config/network-manifest.json`.

`up` rebuilds the visualizer bundle with Trunk when `visualizer/dist` is missing or older than `visualizer/src`, so the gateway never serves an empty document root. Pass `--skip-ui` to start without touching it.

Useful commands:

```bash
./setup.sh doctor                # check external tool availability
./setup.sh check                 # validate generated files and version agreement
./setup.sh status                # show Compose status
./setup.sh ports                 # print generated RPC/WS routes
./setup.sh logs --service validator1 --follow
./setup.sh plugin build          # build the observer plugin JAR
./setup.sh down                  # stop containers; preserve chain data
./setup.sh reset --validators 5 --rpc-nodes 2
./setup.sh destroy               # remove generated containers, keys, and chain state
```

`init` refuses to overwrite existing generated node data unless you pass `--force`. Use `down`/`up` for a normal restart and `destroy`/`init` only when you want a new chain. Changing node counts or the subnet requires `destroy` first; `./setup.sh render --force` only regenerates the same topology.

All generated files are ignored by Git. After changing the topology, restart the gateway so `/network-manifest.json` reflects the new manifest.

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

RPC node *n* publishes `rpc_base + (n - 1) * rpc_stride` on loopback, with the WebSocket and GraphQL ports immediately above it. With the shipped defaults that is HTTP `8545`, `8555`, `8565`, … and WebSocket `8546`, `8556`, `8566`, …. The first RPC node can be used by MetaMask with chain ID `1337` at `http://127.0.0.1:8545`. Generated RPC CORS accepts local development and browser-extension origins.

## Optional observer mode

The observer plugin reports node-local events and received peer messages to the Rust collector. It does not claim that an incoming peer is the global sender or QBFT proposer.

Observer startup builds the plugin automatically when the JAR is missing, using the committed Gradle wrapper (`gradlew.bat` on Windows) and the versions from `besu-net.toml`:

```bash
./setup.sh up --observer
```

Inspect the stream through the gateway:

```bash
curl -sS http://localhost:8080/collector/api/v1/snapshot | jq
```

The visualizer uses the observer stream when available and falls back to direct RPC. Proposal/prepare/commit wires mean "received from peer"; local block and transaction events are not drawn as invented peer arrows. Raw-only payloads may omit height, round, or artifact hashes.

The observation wire format is versioned by `[schema].observation` in `besu-net.toml`. The Java plugin, the Rust collector, and a shared fixture at `collector/contract-fixtures/` each assert against it, so the three cannot silently diverge.

## Sending a transaction

The JavaScript example uses the generated first RPC route:

```bash
cd javascript-app
npm ci
npm run compile
BESU_RPC_URL=http://localhost:8080/rpc/rpcnode1 npm run deploy:besu
```

The Java example is under `java-dapp/`; it requires Maven and its `compile-contract.sh` helper is POSIX-only.

## Stop, reset, and troubleshooting

Normal stop, preserving chain data:

```bash
./setup.sh down
```

Full reset, deleting generated keys and chain state:

```bash
./setup.sh destroy
./setup.sh init
./setup.sh up
```

`destroy` removes generated data in-process. On Linux, if Docker created files the invoking user cannot delete, it falls back to a short-lived root container to clear them; on Windows and macOS that fallback is never needed.

If Docker reports that a network is still in use, stop the observer profile too:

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

The repository is a Cargo workspace. `besu-net` and the collector build for the host; the visualizer is wasm-only and is therefore excluded from the default members:

```bash
cargo test                                                    # besu-net + collector
cargo check -p besu-visualizer --target wasm32-unknown-unknown
```

Rebuild the visualizer bundle after UI changes:

```bash
cd visualizer
trunk build --release
trunk serve --port 8081
```

Open <http://localhost:8081>; it still expects the gateway at `localhost:8080`. This is a visualizer development loop, not a prerequisite for starting the generated Besu network itself.

Build and test the observer plugin directly:

```bash
cd besu-observer-plugin
./gradlew clean test jar      # gradlew.bat on Windows
```

Component-specific instructions:

- [`besu-observer-plugin/README.md`](besu-observer-plugin/README.md)
- [`collector/README.md`](collector/README.md)
- [`visualizer/README.md`](visualizer/README.md)
- [`javascript-app/README.md`](javascript-app/README.md)
- [`java-dapp/README.md`](java-dapp/README.md)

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

## Author
Author: mimanshu-maheshwari
Co-authored with Codex ChatGpt
