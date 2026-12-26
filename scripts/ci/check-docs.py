#!/usr/bin/env python3
"""Validate the repository's documentation-only CI contract.

Hygiene-only. Checks that required spec documents exist, that local
Markdown links resolve, and that no document records a machine's home folder. Deliberately does NOT pin the prose of the spec:
tightening or rewording is the author's call, not the CI's.
"""

from pathlib import Path
import re
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[2]
DOC_ROOT = ROOT / "specs" / "001-frontend-onboarding"

REQUIRED_FILES = (
    DOC_ROOT / "plan.md",
    DOC_ROOT / "research.md",
    DOC_ROOT / "spec.md",
    DOC_ROOT / "tasks.md",
)


def check_required_files(errors: list[str]) -> None:
    for path in REQUIRED_FILES:
        if not path.is_file():
            errors.append(f"missing required document: {path.relative_to(ROOT)}")


def check_local_markdown_links(errors: list[str]) -> None:
    link_pattern = re.compile(r"(?<!!)\[[^]]+\]\(([^)]+)\)")
    documents = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", "*.md"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.split("\0")
    for relative_path in documents:
        document = ROOT / relative_path
        # Git's index may still contain a document deleted in the working tree.
        if not relative_path or not document.is_file():
            continue
        for raw_target in link_pattern.findall(document.read_text()):
            target = raw_target.strip().split(maxsplit=1)[0].strip("<>")
            if not target or re.match(r"^[a-z][a-z0-9+.-]*:", target) or target.startswith("#"):
                continue
            # These links intentionally point at the sibling haex-vault 2.x (Legacy) repository,
            # which is not checked out in this repository's CI workspace.
            if target.startswith("../../../../haex-vault-legacy/"):
                continue
            target_path = (document.parent / target.split("#", 1)[0]).resolve()
            if not target_path.exists():
                errors.append(
                    f"broken local Markdown link in {document.relative_to(ROOT)}: {target}"
                )


# A home folder at the start of an absolute path: `/home/x`, `/Users/x`, `C:\Users\x` (also JSON-escaped).
# Not `<vault>/home/run` or `runtime/home/x`, which are relative, and not `/home/...` without a name.
HOME_FOLDER = re.compile(r"(?<![\w>./-])(?:/home/|/Users/|[A-Za-z]:\\{1,2}Users\\{1,2})([A-Za-z0-9_][\w.-]*)")
# A few specs use a home path to illustrate a user-selected file path or generated model call, and
# a delivered spaex rule names the home folder of a container image as an allowed path.
# Scope those examples to their exact source documents; a username alone is not proof of a placeholder.
EXAMPLE_HOME_USERS = {
    ".spaex/constitution.d/com.github.haexmas.atoms.repo-safety/no-local-absolute-paths.md": {"app"},
    ".spaex/constitution.md": {"app"},
    "specs/048-encrypted-folders/research.md": {"anna"},
    "specs/082-agent-harness/runs/baseline/hermes-4-14b.json": {"user"},
    "specs/087-agent-chains/runs/chain/next-area-c1/claude-sonnet-5-5.json": {"user"},
    "specs/087-agent-chains/runs/steps/day-bounds/claude-sonnet-5-5.json": {"user"},
}


def check_home_folders(errors: list[str]) -> None:
    """Specs and documents must not record the home folder of the machine they were written on."""
    documents = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", "specs", "docs", "*.md"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.split("\0")
    for relative_path in sorted(set(documents)):
        document = ROOT / relative_path
        if not relative_path or not document.is_file():
            continue
        try:
            text = document.read_text()
        except UnicodeDecodeError:
            continue
        for match in HOME_FOLDER.finditer(text):
            if match.group(1).lower() not in EXAMPLE_HOME_USERS.get(relative_path, set()):
                errors.append(f"home folder of a machine in {relative_path}: {match.group(0)}")


def main() -> int:
    errors: list[str] = []
    check_required_files(errors)
    check_local_markdown_links(errors)
    check_home_folders(errors)

    if errors:
        print("Documentation checks failed:", file=sys.stderr)
        for error in errors:
            print(f"- {error}", file=sys.stderr)
        return 1

    print("Documentation checks passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
