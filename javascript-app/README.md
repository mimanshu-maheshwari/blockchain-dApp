# JavaScript dApp

Hardhat project containing the sample contract, deployment scripts, and optional frontend.

Prerequisites: Node.js 20+, npm, and a running Besu gateway at `http://localhost:8080`.

```bash
cd javascript-app
npm ci
npm run compile
BESU_RPC_URL=http://localhost:8080/rpc/rpcnode1 npm run deploy:besu
```

Run the available tests with `npm test` (if configured). `artifacts/`, `cache/`, and `node_modules/` are generated and ignored.
