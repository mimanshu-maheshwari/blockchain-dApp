# Java dApp

Minimal Java/Maven example for compiling the sample contract and exercising Besu JSON-RPC.

Prerequisites: JDK 17+ and Maven. Start the repository Compose network first.

```bash
cd java-dapp
mvn test
./compile-contract.sh
```

The generated `target/` directory is local build output and should not be committed.
