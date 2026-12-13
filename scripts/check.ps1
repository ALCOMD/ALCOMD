$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Resolve-Path (Join-Path $PSScriptRoot ".."))
. (Join-Path $PSScriptRoot "common.ps1")

Assert-RepositoryToolchain
$lockSnapshot = Get-LockFileSnapshot

cargo run --locked --package xtask -- check
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --no-fail-fast
cargo check --locked --package alcomd-gui

npm run check
npm run build
npm run test --workspace @alcomd/sdk --workspace @alcomd/extension-sdk
Invoke-MetadataValidator
& $script:RepositoryPython.Executable @($script:RepositoryPython.PrefixArguments) ./scripts/check-native-sdk.py

Assert-LockFileSnapshot $lockSnapshot
