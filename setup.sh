#!/usr/bin/env bash
set -Eeuo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec cargo run --manifest-path "${ROOT_DIR}/tools/besu-net/Cargo.toml" -- "$@"
