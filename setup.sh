#!/usr/bin/env bash
# Thin wrapper around the besu-net CLI, which holds the actual implementation.
# Equivalent entrypoints: setup.ps1 (PowerShell) and setup.cmd (cmd.exe).
set -Eeuo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec cargo run -q --manifest-path "${ROOT_DIR}/tools/besu-net/Cargo.toml" -- --root "${ROOT_DIR}" "$@"
