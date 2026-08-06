# Besu Network Visualizer

Educational, read-only visualization of the local QBFT network.
Accuracy takes priority over speculative animation: configured, observed, and inferred state must remain distinguishable.

## Architecture

### Stage 1 — MVP: direct Besu RPC

    Browser egui/eframe WASM
      └── visualizer-gateway:8080
            ├── /ws/validator1 → validator1:8546
            ├── /ws/validator2 → validator2:8546
            ├── /ws/validator3 → validator3:8546
            ├── /ws/validator4 → validator4:8546
            └── /ws/rpcnode    → rpcnode:8546

The browser observes heads, pending/dropped transactions, peers, validators, blocks, and signer metrics through each node's JSON-RPC/WebSocket endpoint.

MVP accuracy boundary:

- Show peer topology as sampled state reported by nodes.
- Show which nodes observed a transaction or block; do not invent its peer-to-peer route.
- Show a completed block's QBFT round only when it can be decoded accurately.
- Do not label any value as the live active round.

### Stage 2 — received peer-message observations

    Besu observer plugin on each node
      └── http://collector:9080
            └── collector WebSocket
                  └── egui/eframe WASM

Docker-internal communication uses Compose service names (validator1–validator4, rpcnode, and collector). The base services use test-besu-network; the observer profile adds besu-observer-network for collector traffic. Browser-facing URLs use localhost.

Phase two may animate Proposal, Prepare, Commit, and RoundChange messages only as “received from peer.” It must not claim globally complete sends or infer unavailable height/round data.

Kafka is optional and deferred. Add it behind collector only when durable replay, multiple consumers, or longer retention is required.

## Completed foundation

- [x] Declare the Besu version once, in `besu-net.toml`, and interpolate it into generated Compose.
- [x] Keep node, monitoring, and collector ports internal; publish only the visualizer gateway.
- [x] Restrict RPC namespaces and local browser origins.
- [x] Generate a non-secret manifest with service identities and same-origin gateway paths.
- [x] Generate validator static-peer endpoints using service DNS with Besu `--Xdns-enabled=true`.
- [x] Add a Caddy gateway on `test-besu-network` for static assets, RPC, WS, and collector paths.
- [x] Isolate observer collector traffic on `besu-observer-network` while attaching observer-enabled nodes and the gateway to both networks.
- [x] Select the `test-besu-network` P2P address when Besu services are dual-homed.
- [x] Add the Rust visualizer domain model, reducer, RPC fleet, graph rendering, inspectors, filters, reconnect handling, and bounded history.
- [x] Add source implementations for the in-memory Rust collector and Besu observer plugin.
- [x] Add a containerized collector and optional observer Compose override that requires the prebuilt plugin JAR.
- [x] Validate both the default Compose model and the pinned observer-profile model.
- [x] Add the Rust `besu-net` CLI for dynamic validator/RPC generation and lifecycle operations.

## Dynamic topology hardening

- [x] Classify RPC clients from the manifest role so rpcnode1/rpcnode2 and other generated IDs work.
- [x] Remove the legacy static Compose, Besu, and Prometheus files; the generator is the only source.
- [x] Generate runtime Besu config and host allowlists from the requested topology.
- [x] Derive node addresses and p2p-host selection from a custom subnet.
- [x] Serve the current generated network manifest from the gateway without stale build output.
- [x] Add generated Prometheus exposure and Grafana provisioning.
- [x] Configure generated RPC CORS, DNS resolution, and WebSocket APIs/ports.
- [x] Refuse startup when generated topology/network state does not match the requested configuration.
- [x] Remove container-owned generated node data during destroy.

## Portability and configuration hardening

- [x] Introduce `besu-net.toml` as the single source for versions, schema numbers, images, ports, networks, and topology, with precedence: defaults < file < `BESU_NET_*` < CLI flags.
- [x] Generate Compose from typed structs via `serde_yaml` instead of escaped string literals, and assert the output round-trips as valid YAML.
- [x] Run all Besu operator commands inside the pinned `hyperledger/besu` image; drop the host Besu installation and `BESU_BIN_PATH`.
- [x] Replace `openssl`, `mkdir`, `rm -rf`, `curl`, `sha256sum`, and `tar` subprocesses with `std::fs` and Rust crates.
- [x] Use `--mount type=bind` and strip the Windows `\\?\` prefix so drive-letter paths reach Docker intact.
- [x] Pass `--user uid:gid` on Unix so generated files are owned by the invoking user; attempt in-process deletion before escalating to a root container.
- [x] Add `setup.ps1` and `setup.cmd` beside `setup.sh`, and pass `--root` so the CLI no longer operates on the caller's working directory.
- [x] Fold `build-plugin.sh` and `prepare-besu.sh` into `besu-net plugin build`; resolve executables with Windows `.exe`/`.cmd`/`.bat` probing.
- [x] Commit the Gradle wrapper and drive `besuVersion`/`pluginVersion` from `besu-net.toml`, with `gradle.properties` as a standalone fallback.
- [x] Add a root Cargo workspace with the wasm-only visualizer excluded from default members, and build the collector image from the repository root.
- [x] Add `besu-net doctor` to report external tool availability with per-platform hints.
- [x] Rebuild the visualizer bundle on `up` when it is missing or stale, with `--skip-ui` to opt out.
- [x] Emit `version.properties` from Gradle so the plugin reports built versions rather than hardcoded literals.
- [x] Assert schema and version agreement across `besu-net.toml`, the collector, the plugin, and the shared contract fixture.
- [x] Raise the shared contract fixture to observation schema 2, matching the plugin and collector; it had been left at 1 and the collector test was failing.
- [x] Serve the network manifest from outside the read-only site root, so the gateway starts even when the visualizer bundle has never been built.
- [x] Force a rebuild of build-backed Compose services on `up --observer`, so a stale `besu-observation-collector` image tag is never silently reused.
- [x] Exclude the Besu version from the topology guard, so bumping it no longer demands a chain wipe; reuse derived key artifacts so `render` stays offline.
- [ ] Verify the full `init`/`up`/`down` cycle on macOS and Linux; only Windows has been exercised end to end so far.
- [ ] Decide whether the generated collector service should carry the hardening options (`read_only`, `cap_drop`, `no-new-privileges`, tmpfs) that the deleted legacy overlay had.

## MVP work

- [x] Pass 15 native visualizer tests, wasm32-unknown-unknown checking, and a Trunk release build.
- [x] Smoke-test the release build in headless Chrome against the gateway.
- [x] Verify all five gateway HTTP/WS routes and live block progression.
- [x] Deploy `SimpleStorage` through the gateway and verify bytecode on all five nodes.
- [x] Verify chain height, validator set, block details, and signer metrics through live RPC.
- [ ] Confirm bounded history, event-drop accounting, pause/filter/clear controls, pan/zoom, dragging, and inspectors in-browser.
- [ ] Add automated browser testing with a mock WebSocket JSON-RPC server.
- [x] Run the live acceptance scenario: five healthy nodes, five plugin startups, 621 collector observations, gateway RPC/WS, Trunk build, and headless Chrome canvas.

## Phase-two work

- [x] Build the plugin against Besu 26.7.0/JDK 25 and pass all 5 plugin tests.
- [x] Pass all collector tests for ingestion, deduplication, snapshots, validation, and bounded history.
- [x] Start observer profile on the isolated network; all five plugins registered and collector snapshot contained 621 observations during acceptance.
- [x] Add the collector snapshot/WebSocket data source to the visualizer without changing the RPC topology fallback.
- [x] Render bounded sender-to-receiver wire pulses and fading incoming message labels.
- [x] Surface plugin queue drops, observer sequence gaps, raw-only decoding, reconnects, and incomplete history.
- [x] Run live observer acceptance across validator1–validator4.

## Propagation accuracy notes

- [x] Keep local block/transaction observations node-only; never render them as peer arrows.
- [x] Render incoming ETH transaction/block messages only with a mapped sender and receiving node.
- [x] Mark raw-only payloads, missing artifact hashes, sequence gaps, and unavailable proposal evidence as incomplete; never infer outbound sends.
- [ ] Add deeper Besu protocol instrumentation if complete outbound propagation paths are required for an operational tool.

## Deferred

- [ ] Decide whether Kafka-backed persistence/replay is justified after the direct-RPC and collector paths are working.
- [ ] Add authentication, TLS, public-hosting safeguards, durable history, and operational monitoring before treating this as a production debugging tool.

## Documentation and shutdown status

- [x] Document beginner start, verify, stop, restart, and full-reset steps in README.md.
- [x] Remove `scripts/setup-legacy.sh`: it required `sudo`/`mapfile`, its `ROOT_DIR` broke when it moved into `scripts/`, and its port scheme contradicted the generator's. Git history preserves it.
- [x] Document the observer overlay shutdown command and the network Resource is still in use recovery.
- [x] Explain that docker compose down preserves chain data, while setup.sh regenerates the local network.
- [x] Validate README.md with git diff --check.
- [x] Decide to keep the observer overlay separate: it changes Besu startup options, requires a separately built plugin JAR, and owns the dedicated observer network.

## GitHub publishing checklist

### Safe to push

Push the source, configuration templates, and documentation:

- README.md, TODO.md, .gitignore, .dockerignore, .markdownlint.json
- besu-net.toml — the single source of truth for versions and topology; contains no secrets
- setup.sh, setup.ps1, setup.cmd
- Cargo.toml and Cargo.lock at the repository root (workspace manifest and shared lockfile)
- tools/besu-net/ source and Cargo.toml
- config/besu/qbftConfigFile.json and its tracked .bkp file
- config/network-manifest.example.json
- besu-observer-plugin/ source, build.gradle, gradle.properties, and the Gradle wrapper (gradlew, gradlew.bat, gradle/wrapper/)
- collector/ source, contract fixtures, Cargo.toml, Dockerfile, and README
- visualizer/ Rust source, Cargo.toml, Trunk.toml, HTML, and example network configuration
- javascript-app/hardhat.config.js and the existing contract, scripts, package manifests, and lockfiles
- Other pre-existing tracked application files that contain no credentials

Before committing, inspect the staged file list:

```bash
git status --short
git diff --cached --name-only
```

### Do not push

Never commit secrets, private keys, generated chain state, or local build output:

- The generated root .env, config/besu/.env, javascript-app/.env, or any other .env file
- besu-net.local.toml, if used for machine-specific overrides
- compose.generated.yaml, compose.observer.generated.yaml, Caddyfile.generated, prometheus.generated.yml
- config/nodes/, config/besu/networkFiles/, generated genesis.json, static-nodes.json, and config/network-manifest.json
- besu-observer-plugin/build/ and generated plugin JARs
- target/ at the repository root, Java target/ directories, and any **/build/ output
- **/node_modules/, javascript-app/artifacts/, and javascript-app/cache/
- visualizer/dist/ and generated network-manifest.json (rebuild with Trunk)
- .runtime/, logs, screenshots, and temporary files
- .agents/, .codex/, editor metadata, and machine-specific tooling state

Use git add with explicit paths rather than git add . until the first clean commit has been reviewed.

## Remaining TODO guidance

The unchecked items are intentional; none blocks the current educational MVP or the commit. The live/headless checks confirm loading and data flow, not every interactive gesture.

### Keep for the next MVP/release pass

- Automated browser tests with mock RPC/collector streams: recommended regression protection beyond the current native tests and headless smoke test.
- A freshly generated five-node acceptance run before publishing a release: the current live run validated the assembled stack, but a clean-state run remains useful.

### Defer safely

- Kafka persistence/replay is optional for the current bounded, educational observer and can wait until durable history or multiple consumers are needed.
- Authentication, TLS, public-hosting safeguards, durable history, and operational monitoring are not needed for a local demo, but are mandatory before calling this a trustworthy live operations tool.
