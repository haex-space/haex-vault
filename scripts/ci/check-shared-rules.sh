#!/usr/bin/env bash
# Rules that must have one implementation (CONTEXT.md, "Shared rules"). ast-grep comes from the
# devShell; CI installs it in the same version.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
ast-grep test --skip-snapshot-tests
ast-grep scan
