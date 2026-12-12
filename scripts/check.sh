#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
source ./scripts/common.sh

assert_repository_toolchain
lock_snapshot="$(get_lock_file_snapshot)"

cargo run --locked --package xtask -- check
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --no-fail-fast
cargo check --locked --package alcomd-gui

npm run check
npm run build
npm run test --workspace @alcomd/sdk --workspace @alcomd/extension-sdk
invoke_metadata_validator
"${REPOSITORY_PYTHON[@]}" ./scripts/check-native-sdk.py

assert_lock_file_snapshot "$lock_snapshot"
