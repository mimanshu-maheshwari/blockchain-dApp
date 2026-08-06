#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BESU_VERSION="26.7.0"
EXPECTED_SHA256="21129fbd34468182ef134fca78989450f2bd8205e18ed87e75b1a420141ba209"
DESTINATION="${SCRIPT_DIR}/.besu-dist/besu-${BESU_VERSION}"
ARCHIVE_URL="https://github.com/besu-eth/besu/releases/download/${BESU_VERSION}/besu-${BESU_VERSION}.tar.gz"

if [[ -f "${DESTINATION}/lib/besu-plugin-api-${BESU_VERSION}.jar" ]]; then
  echo "Besu ${BESU_VERSION} is already prepared at ${DESTINATION}"
  exit 0
fi

mkdir -p "${SCRIPT_DIR}/.besu-dist"
TEMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TEMP_DIR}"' EXIT

curl --fail --location --retry 2 --output "${TEMP_DIR}/besu.tar.gz" "${ARCHIVE_URL}"
printf '%s  %s\n' "${EXPECTED_SHA256}" "${TEMP_DIR}/besu.tar.gz" | sha256sum --check --status
tar -xzf "${TEMP_DIR}/besu.tar.gz" -C "${SCRIPT_DIR}/.besu-dist"

test -f "${DESTINATION}/lib/besu-plugin-api-${BESU_VERSION}.jar"
echo "Prepared Besu ${BESU_VERSION} at ${DESTINATION}"
