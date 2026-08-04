#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -z "${BESU_HOME:-}" ]]; then
  "${SCRIPT_DIR}/prepare-besu.sh"
  BESU_HOME="${SCRIPT_DIR}/.besu-dist/besu-26.7.0"
fi

export BESU_HOME
exec gradle --project-dir "${SCRIPT_DIR}" clean test jar --console=plain
