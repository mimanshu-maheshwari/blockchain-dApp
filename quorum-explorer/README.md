# Quorum explorer configuration

This directory contains the explorer configuration used for local network experiments. It is configuration-only; generated explorer state and logs should remain outside Git.

Prerequisites: Docker Compose and the Besu network from the repository root.

Inspect or validate the configuration with:

```bash
cd quorum-explorer
test -f config.json
```

Use the root README for starting and stopping the supported visualizer/collector stack.
