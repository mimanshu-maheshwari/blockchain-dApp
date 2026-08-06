# Besu visualizer

Rust/egui WebAssembly visualizer for educational, read-only inspection of the local QBFT network. RPC mode shows local node observations; the observer profile adds received peer-message and typed transaction/block propagation events.

Prerequisites: Rust with `wasm32-unknown-unknown` and Trunk. Start the root gateway before opening the app.

The generated network expects a prebuilt `visualizer/dist/` bundle. Rebuild it with Trunk after UI changes, then restart the gateway or the full network so the latest assets are served.

```bash
cd visualizer
cargo test
trunk build --release
trunk serve --port 8081
```

Open `http://localhost:8081` for development, or use the root Compose gateway at `http://localhost:8080`. Local block/head/transaction events are not peer arrows; wires are drawn only for mapped, observed incoming messages. `target/` and `dist/` are generated. The dev server is for iterating on the UI; the root network still serves the built bundle from `visualizer/dist/`.
