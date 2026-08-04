# Besu QBFT network and egui visualizer

This repository runs a five-node Hyperledger Besu QBFT development network and an educational egui/eframe WebAssembly visualizer. The default deployment uses one Docker Compose project and one browser-facing endpoint:

```text
browser -> http://localhost:8080 (Caddy)
                    |-- /rpc/<service> -> <service>:8545
                    |-- /ws/<service>  -> <service>:8546
                    `-- /collector/*   -> collector:9080 (observer profile)
```

Besu nodes, monitoring, and Caddy join the `test-besu-network` Docker network. When the observer profile is enabled, Besu nodes and Caddy also join the dedicated `besu-observer-network`; the collector joins only that observer network. Docker-internal traffic uses Compose service names (`validator1`–`validator4`, `rpcnode`, and `collector`). The browser only sees Caddy at `localhost:8080`; it cannot resolve Docker-only names.

## Small steps: start, use, and stop

If you are new to the project, use these commands from the repository root.

### 1. Install prerequisites

Install Docker Engine with Compose, Besu 26.7.0, OpenSSL, Rust/Trunk, and Node.js/npm. The full list is below.

### 2. Start everything

```bash
./setup.sh
cd visualizer && trunk build --release && cd ..
docker compose up -d
```

Open <http://localhost:8080> in your browser. Check that the gateway is alive:

```bash
curl http://localhost:8080/healthz
docker compose ps
```

### 3. Stop everything (keep your chain data)

```bash
docker compose down
```

This stops and removes the containers but keeps generated chain data on disk. Start again with `docker compose up -d`.

### 4. Completely reset the local network

Only do this when you want to erase the local blockchain and generate a new one:

```bash
docker compose down
./setup.sh
docker compose up -d
```

`setup.sh` removes and regenerates generated node data, keys, genesis, peers, and the browser manifest. Do not run it to merely restart the project.

### 5. Stop the optional observer setup

If you started the observer profile, stop its collector and dedicated observer network with both files and the profile flag:

```bash
docker compose -f compose.yaml -f compose.observer.yaml --profile observer down
```

To stop the observer stack and remove its containers, networks, and volumes too:

```bash
docker compose -f compose.yaml -f compose.observer.yaml --profile observer down --volumes --remove-orphans
```

The equivalent cleanup for the normal stack is:

```bash
docker compose down --volumes --remove-orphans
```

Use `--volumes` only if you intentionally want Docker volumes deleted as well.

### If `docker compose down` says the network is still in use

This usually means the observer overlay is still running. Stop the overlay with both Compose files to remove the collector and `besu-observer-network`:

```bash
docker compose -f compose.yaml -f compose.observer.yaml --profile observer down --remove-orphans
```

Do not add `--volumes` unless you also want to delete Docker volumes. After this command, both Compose networks can be removed because the collector and Besu containers have been stopped.

## Prerequisites

- Docker Engine with the Compose plugin.
- Besu 26.7.0 (the `besu` CLI is used by `setup.sh`).
- OpenSSL, `sudo`, and standard POSIX utilities.
- Rust 1.96+, the `wasm32-unknown-unknown` target, and Trunk.
- Node.js/npm for optional Hardhat deployment.

## First run (fresh local network)

`setup.sh` generates validator keys, genesis, static peers, node data directories, and the browser manifest. It removes previously generated node data, so run it only when you intentionally want a new chain.

```bash
./setup.sh
cd visualizer && trunk build --release && cd ..
docker compose up -d
docker compose ps
```

Caddy serves `visualizer/dist` at <http://localhost:8080>; health is <http://localhost:8080/healthz>. Follow logs with `docker compose logs -f validator1`. Stop containers without deleting data with `docker compose down`.

## Verify through the gateway

Normal Compose does not publish direct Besu host ports. Use Caddy routes:

```bash
RPC=http://localhost:8080/rpc/rpcnode
curl -s -X POST "$RPC" -H 'Content-Type: application/json' --data '{"jsonrpc":"2.0","method":"eth_chainId","params":[],"id":1}' | jq
curl -s -X POST "$RPC" -H 'Content-Type: application/json' --data '{"jsonrpc":"2.0","method":"eth_blockNumber","params":[],"id":1}' | jq
curl -s -X POST "$RPC" -H 'Content-Type: application/json' --data '{"jsonrpc":"2.0","method":"qbft_getValidatorsByBlockNumber","params":["latest"],"id":1}' | jq
curl -s -X POST "$RPC" -H 'Content-Type: application/json' --data '{"jsonrpc":"2.0","method":"net_peerCount","params":[],"id":1}' | jq
```

HTTP routes are `/rpc/validator1` through `/rpc/validator4` and `/rpc/rpcnode`. WebSocket routes are `/ws/validator1` through `/ws/validator4` and `/ws/rpcnode`; Caddy proxies upgrades to the matching Besu service. The generated `config/network-manifest.json` records these same-origin paths; rebuild after regenerating it.

The base Compose file also publishes rpcnode directly on loopback: JSON-RPC `http://127.0.0.1:8545`, WebSocket `ws://127.0.0.1:8546`, and GraphQL `http://127.0.0.1:8547`. MetaMask can use `http://127.0.0.1:8545` with chain ID `1337`; the Caddy URL `http://localhost:8080/rpc/rpcnode` remains the browser-friendly alternative.

## Hardhat example contract

```bash
cd javascript-app
npm install
npm run compile
npm run deploy:besu
```

Hardhat defaults to `http://localhost:8080/rpc/rpcnode`. An ignored local `javascript-app/.env` may override `BESU_RPC_URL` with a stale direct-port URL; force the gateway when needed:

```bash
BESU_RPC_URL=http://localhost:8080/rpc/rpcnode npm run deploy:besu
```

## Optional observer profile

`compose.observer.yaml` is an overlay, not a second Besu deployment. Always pass both files: it adds one `collector`, augments the existing five Besu services with the plugin, and creates the dedicated `besu-observer-network`. Besu nodes and the gateway join both networks; the collector stays off the base network.

```bash
./besu-observer-plugin/build-plugin.sh
docker compose -f compose.yaml -f compose.observer.yaml --profile observer up -d --build
```

Plugins post to `http://collector:9080` on the shared network. Inspect observations from the host through Caddy:

```bash
curl -s http://localhost:8080/collector/api/v1/snapshot | jq
```

Events are bounded and received-side: a peer-message event means a node received a message from a peer, not a globally complete send path or history. Local `BlockAccepted`, `BlockAdded`, `newHeads`, and transaction-pool events are node-local observations; they do not identify who created or sent the artifact. Incoming ETH transaction/block events animate a wire only when the sender maps to a configured service. Payloads may be `raw_only`, omit artifact hashes, and do not expose outbound sends, so the UI marks provenance as unknown/incomplete instead of inferring it. In QBFT, proposer identity is shown only when supported by observed proposal/header evidence; `rpcnode` is not assumed to be the proposer. Kafka, durable replay, authentication, TLS, and public-hosting safeguards are deferred.

When the observer stream is available, the visualizer connects to `/collector/api/v1/stream` in the browser. Incoming peer messages appear as short-lived typed labels such as `IN PREPARE` and `IN COMMIT` above the receiving node and as a bright directional pulse on only the mapped sender-to-receiver wire. The activity panel identifies Proposal, Prepare, Commit, and RoundChange colors; the inspector and event timeline retain message code, payload metadata, decoding status, provenance, and observer health. A `stream_gap` or reconnect marks the observer as reconciling and requests a fresh snapshot; RPC topology and node state remain available as the fallback. Unknown peers are shown without fabricating a wire, and the UI does not claim outbound messages.

The current acceptance run verified five healthy Besu nodes, five plugin startups, 621 collector observations, gateway RPC and WebSocket routes, a Trunk release build, and a headless Chrome canvas smoke test.

## Visualizer development

With the gateway running, use `cd visualizer && trunk serve --port 8081` and open <http://localhost:8081>. The app still depends on the gateway at `localhost:8080`; the single published URL is produced by `trunk build --release` plus Caddy.

## Useful checks and limitations

```bash
docker compose config --quiet
docker compose -f compose.yaml -f compose.observer.yaml --profile observer config --quiet
docker compose ps
docker compose logs --tail=100 validator1 validator2 validator3 validator4 rpcnode
```

Rust, collector, and plugin test suites validate components/configuration. The visualizer is educational and read-only; it has no durable history, authentication, or production-grade debugging guarantees.

## References

- [Besu QBFT tutorial](https://docs.besu-eth.org/private-networks/tutorials/qbft)
- [Besu private networks](https://docs.besu-eth.org/private-networks)
- [Besu plugin API](https://docs.besu-eth.org/plugins)
- [Trunk](https://trunkrs.dev/)
