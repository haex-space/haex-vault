#!/usr/bin/env bash
# Builds ../backend/backend.wasm from this crate (spec 110, T057). Run it after changing src/ or
# wit/, then rebuild the bundle with `HAEX_WRITE_E2E_FIXTURES=1 cargo test --test extension_e2e_fixtures`.
# Needs the wasm32-unknown-unknown target, lld and wasm-tools: `nix develop` in the vault-sdk
# repository has the first two, `nix shell nixpkgs#wasm-tools` the third. See ../SOURCE.md.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
cargo build --release --locked --target wasm32-unknown-unknown
mkdir -p ../backend
wasm-tools component new target/wasm32-unknown-unknown/release/backend_test.wasm -o ../backend/backend.wasm
ls -l ../backend/backend.wasm
