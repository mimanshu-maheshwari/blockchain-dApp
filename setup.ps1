#!/usr/bin/env pwsh
# Thin wrapper around the besu-net CLI, which holds the actual implementation.
# Equivalent entrypoints: setup.sh (bash) and setup.cmd (cmd.exe).
#Requires -Version 5.1
$ErrorActionPreference = 'Stop'

$RootDir = $PSScriptRoot
& cargo run -q --manifest-path (Join-Path $RootDir 'tools/besu-net/Cargo.toml') -- --root $RootDir @args
exit $LASTEXITCODE
