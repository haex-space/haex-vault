#!/usr/bin/env bash
# Rules that must have one implementation (CONTEXT.md, "Shared rules"). CI installs ast-grep in
# the version of the Nix lock; locally it comes from that lock.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
if command -v ast-grep >/dev/null 2>&1; then
  run=(ast-grep)
else
  run=(env -u LD_LIBRARY_PATH nix shell --inputs-from . nixpkgs#ast-grep -c ast-grep)
fi
"${run[@]}" test --skip-snapshot-tests
"${run[@]}" scan
