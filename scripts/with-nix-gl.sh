#!/usr/bin/env bash
# Runs a command with Nix's Mesa as its GL stack when it runs in haex-vault's Nix devShell, through
# the devShell's `haex-nix-gl` (atoms `haex-vault` molecule); anywhere else (CI, Windows, a host
# toolchain) the command runs unchanged.
set -euo pipefail

if [ -n "${IN_NIX_SHELL:-}" ] && command -v haex-nix-gl >/dev/null; then
  exec haex-nix-gl "$@"
fi
exec "$@"
