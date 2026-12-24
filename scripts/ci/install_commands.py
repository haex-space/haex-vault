#!/usr/bin/env python3
"""Writes one method's commands from packaging/install-methods.json as files the probes run.

    python3 scripts/ci/install_commands.py <method> <out dir>

The distribution containers have no JSON reader, so the probe gets files: `install-stable.sh` and
`update.sh` are the page's commands byte for byte, `install-candidate.sh` is the install command with
the method's `candidate` replacements (spec 124, contracts/candidate-channel.md), and
`candidate.tsv` holds those replacements, one `<from><tab><to>` per line.
"""

from __future__ import annotations

from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import install_test_matrix  # noqa: E402


def for_candidate(method: dict) -> str:
    """The install commands with the stable channel's address replaced by the candidate's."""
    commands = method["commands"]["install"]
    for replacement in method.get("candidate", []):
        if replacement["from"] not in commands:
            raise ValueError(f"{method['id']}: {replacement['from']!r} is not in the install commands")
        commands = commands.replace(replacement["from"], replacement["to"])
    return commands


def files(method: dict) -> dict[str, str]:
    if "commands" not in method:
        raise ValueError(f"{method['id']} has no commands (it is a {method['kind']})")
    written = {
        "install-stable.sh": method["commands"]["install"],
        "update.sh": method["commands"]["update"],
    }
    if method.get("candidate"):
        written["install-candidate.sh"] = for_candidate(method)
        written["candidate.tsv"] = "\n".join(f"{r['from']}\t{r['to']}" for r in method["candidate"])
    return {name: f"{content}\n" for name, content in written.items()}


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print("usage: install_commands.py <method> <out dir>", file=sys.stderr)
        return 2
    methods = {method["id"]: method for method in install_test_matrix.load_methods()}
    if argv[1] not in methods:
        print(f"unknown method {argv[1]!r}, expected one of {', '.join(methods)}", file=sys.stderr)
        return 2
    out = Path(argv[2])
    out.mkdir(parents=True, exist_ok=True)
    for name, content in files(methods[argv[1]]).items():
        (out / name).write_text(content, encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
