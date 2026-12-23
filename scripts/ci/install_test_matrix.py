#!/usr/bin/env python3
"""The install tests of each part, read from packaging/install-methods.json (spec 124, R8).

    python3 scripts/ci/install_test_matrix.py <part> <version> [<job>,...]

prints one line per job (an empty matrix for a job left out), `<job>=<JSON matrix>`, for
`$GITHUB_OUTPUT`. A download method's job is its platform, the others have a job per kind. The workflow
`.github/workflows/install-tests.yml` runs each job over its matrix, so a method or a system added to
the file is tested without touching the workflow. `check-install-methods.py` imports this module to
check that the workflow has every job it emits.

Parts (research R7): `downloads` tests the release files before anything is published, `candidate` the
repositories' candidate channel and the cask of a prerelease, `published` what users get after it.
"""

from __future__ import annotations

import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
METHODS_FILE = ROOT / "packaging" / "install-methods.json"

KINDS_OF_PART = {
    "downloads": ("download",),
    "candidate": ("repository", "homebrew"),
    "published": ("repository", "homebrew"),
}
PARTS = tuple(KINDS_OF_PART)
JOBS = ("linux", "windows", "macos", "android", "repository", "homebrew")


def load_methods(path: Path = METHODS_FILE) -> list[dict]:
    return json.loads(path.read_text(encoding="utf-8"))["methods"]


def entries(methods: list[dict], part: str, version: str) -> dict[str, list[dict]]:
    """Every test of `part`, grouped by job: one per method and system, for downloads also per file."""
    if part not in PARTS:
        raise ValueError(f"unknown part {part!r}, expected one of {', '.join(PARTS)}")
    grouped: dict[str, list[dict]] = {job: [] for job in JOBS}
    for method in methods:
        if method["kind"] not in KINDS_OF_PART[part]:
            continue
        download = method["kind"] == "download"
        for system in method["systems"]:
            test = {"method": method["id"], "system": system["name"]}
            for key in ("image", "runner", "emulation"):
                if key in system:
                    test[key] = system[key]
            if not download:
                grouped[method["kind"]].append(test)
                continue
            for pattern in system.get("files", method["files"]):
                grouped[method["platform"]].append({**test, "file": pattern.replace("{version}", version)})
    return grouped


def main(argv: list[str]) -> int:
    if len(argv) not in (3, 4):
        print("usage: install_test_matrix.py <part> <version> [<job>,...]", file=sys.stderr)
        return 2
    part, version = argv[1], argv[2]
    if part not in PARTS:
        print(f"unknown part {part!r}, expected one of {', '.join(PARTS)}", file=sys.stderr)
        return 2
    wanted = argv[3].split(",") if len(argv) == 4 else list(JOBS)
    unknown = sorted(set(wanted) - set(JOBS))
    if unknown:
        print(f"unknown job {', '.join(unknown)}, expected {', '.join(JOBS)}", file=sys.stderr)
        return 2
    grouped = entries(load_methods(), part, version)
    if not any(grouped[job] for job in wanted):
        print(f"part {part} has no tests for {', '.join(wanted)}", file=sys.stderr)
        return 2
    for job, tests in grouped.items():
        if job not in wanted:
            tests = []
        # An empty matrix is refused by Actions; the workflow skips a job with `[]`.
        print(f"{job}={json.dumps({'include': tests}) if tests else '[]'}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
