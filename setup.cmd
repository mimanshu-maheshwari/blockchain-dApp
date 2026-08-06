@echo off
rem Thin wrapper around the besu-net CLI, which holds the actual implementation.
rem Equivalent entrypoints: setup.sh (bash) and setup.ps1 (PowerShell).
setlocal
set "ROOT_DIR=%~dp0"
cargo run -q --manifest-path "%ROOT_DIR%tools\besu-net\Cargo.toml" -- --root "%ROOT_DIR%." %*
exit /b %ERRORLEVEL%
