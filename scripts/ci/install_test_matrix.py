#!/usr/bin/env python3
"""The install tests of each part, read from packaging/install-methods.json (spec 124, R8).

    python3 scripts/ci/install_test_matrix.py <part> <version> [<platform>,...]

prints one line per platform (an empty matrix for a platform left out), `<platform>=<JSON matrix>`, for `$GITHUB_OUTPUT`. The workflow
`.github/workflows/install-tests.yml` runs a job per platform over that matrix, so a method or a
system added to the file is tested without touching the workflow. `check-install-methods.py`
imports this module to check that the workflow has a job for every platform it emits.

Parts (research R7): `downloads` tests the release files before anything is published.
"""

from __future__ import annotations

import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
METHODS_FILE = ROOT / "packaging" / "install-methods.json"

PARTS = ("downloads",)
PLATFORMS = ("linux", "windows", "macos", "android")
KINDS_OF_PART = {"downloads": ("download",)}


def load_methods(path: Path = METHODS_FILE) -> list[dict]:
    return json.loads(path.read_text(encoding="utf-8"))["methods"]


def entries(methods: list[dict], part: str, version: str) -> dict[str, list[dict]]:
    """Every test of `part`: one entry per method, system and file, grouped by platform."""
    if part not in PARTS:
        raise ValueError(f"unknown part {part!r}, expected one of {', '.join(PARTS)}")
    grouped: dict[str, list[dict]] = {platform: [] for platform in PLATFORMS}
    for method in methods:
        if method["kind"] not in KINDS_OF_PART[part]:
            continue
        for system in method["systems"]:
            files = system.get("files", method["files"])
            for pattern in files:
                entry = {
                    "method": method["id"],
                    "system": system["name"],
                    "file": pattern.replace("{version}", version),
                }
                for key in ("image", "runner", "emulation"):
                    if key in system:
                        entry[key] = system[key]
                grouped[method["platform"]].append(entry)
    return grouped


def main(argv: list[str]) -> int:
    if len(argv) not in (3, 4):
        print("usage: install_test_matrix.py <part> <version> [<platform>,...]", file=sys.stderr)
        return 2
    part, version = argv[1], argv[2]
    wanted = argv[3].split(",") if len(argv) == 4 else list(PLATFORMS)
    unknown = sorted(set(wanted) - set(PLATFORMS))
    if unknown:
        print(f"unknown platform {', '.join(unknown)}, expected {', '.join(PLATFORMS)}", file=sys.stderr)
        return 2
    for platform, tests in entries(load_methods(), part, version).items():
        if platform not in wanted:
            tests = []
        # An empty matrix is refused by Actions; the workflow skips a platform with `[]`.
        print(f"{platform}={json.dumps({'include': tests}) if tests else '[]'}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
