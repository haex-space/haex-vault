#!/usr/bin/env bash
# Starts what `cargo test` and `cargo run` built on Linux (the `runner` in .cargo/config.toml).
#
# Why this exists: sherpa-onnx-sys's build script copies the speech libraries next to the program and
# overwrites them in place. It runs again whenever another worktree builds in the shared target, and a
# test running at that moment lost the relocations of its loaded libraries: it died with SIGSEGV, in
# the middle or after the last test. The extracted archive the copies come from is written only once,
# so the program loads the libraries from there. `cargo` puts the copies into LD_LIBRARY_PATH, which
# wins over any path in the program, hence the same variable here.
set -euo pipefail

program=$1
manifest="$(dirname "${BASH_SOURCE[0]}")/../src-tauri/Cargo.toml"
version=$(sed -nE 's/^sherpa-onnx = \{ version = "=([^"]+)".*/\1/p' "$manifest" | head -n 1)

# <target>/[<triple>/]<profile>/[deps/|examples/]<program>
dir=$(cd "$(dirname "$program")" && pwd)
profile=$dir
case ${profile##*/} in deps | examples) profile=$(dirname "$profile") ;; esac
while [[ $dir != / && ! -d $dir/sherpa-onnx-prebuilt ]]; do dir=$(dirname "$dir"); done

# Without a match (a build without `voice`), the program starts as it would without this script.
for libraries in "$dir/sherpa-onnx-prebuilt/sherpa-onnx-v$version-linux-"*/lib; do
  if [[ -d $libraries ]]; then
    export LD_LIBRARY_PATH="$libraries${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    break
  fi
done

# `pnpm worktrees cargo` holds the build lock until the first program starts. An integration test that
# starts the app itself gets a copy made now: a later build elsewhere replaces the one in the target.
if [[ -n ${HAEX_BUILD_DONE:-} ]]; then
  if [[ ! -e $HAEX_BUILD_DONE ]]; then
    if [[ -x $profile/haex ]]; then cp --reflink=auto "$profile/haex" "$HAEX_TEST_APP_DIR/haex"; fi
    : >"$HAEX_BUILD_DONE"
  fi
  if [[ -x $HAEX_TEST_APP_DIR/haex ]]; then export HAEX_TEST_APP="$HAEX_TEST_APP_DIR/haex"; fi
fi

exec "$@"
