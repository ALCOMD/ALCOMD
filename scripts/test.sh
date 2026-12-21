#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
source ./scripts/common.sh

assert_repository_toolchain
lock_snapshot="$(get_lock_file_snapshot)"

cargo test --locked --workspace
cargo build --locked --package alcomd-core --package alcomd
./scripts/test-m1-auto-start.sh
npm run check

assert_lock_file_snapshot "$lock_snapshot"
