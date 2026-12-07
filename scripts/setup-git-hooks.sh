#!/usr/bin/env bash
set -euo pipefail

repo_root="$(git rev-parse --show-toplevel)"
cd "$repo_root"

configured_hooks_path="$(git config --get core.hooksPath || true)"
if [[ -n "$configured_hooks_path" && "$configured_hooks_path" != ".githooks" ]]; then
  printf 'Refusing to replace existing core.hooksPath: %s\n' "$configured_hooks_path" >&2
  exit 1
fi

git config --local core.hooksPath .githooks
printf 'Installed repository hooks from .githooks.\n'
