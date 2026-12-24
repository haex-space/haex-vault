#!/usr/bin/env python3
"""The cask from which the Homebrew update test starts (spec 124, contracts/install-probes.md).

    python3 scripts/ci/previous_cask.py <tap folder> <tested cask> <version> <out>

Looks in the tap's git history for the newest version below <version> whose disk image can still be
downloaded, and writes the tested cask with that version and its checksums to <out>. The old cask itself is
not used: Homebrew drops cask syntax over time and would refuse it, and the test is about the app's update.
Without such a version it writes nothing and prints nothing; otherwise it prints the version.
"""

from __future__ import annotations

from pathlib import Path
import re
import subprocess
import sys
import urllib.error
import urllib.request

from install_channel import cask_versions, version_key

CASK = "Casks/haex-vault.rb"
FILE = "haexvault-#{version}-macos-#{arch}.dmg"
IMAGE = "https://github.com/haex-space/haex-vault/releases/download/v{0}/haexvault-{0}-macos-aarch64.dmg"
SHA256 = re.compile(r'"([0-9a-f]{64})"')


def git(tap: str, *arguments: str) -> str:
    return subprocess.run(["git", "-C", tap, *arguments], stdout=subprocess.PIPE, check=True, text=True).stdout


def history(tap: str) -> list[str]:
    commits = git(tap, "log", "--format=%H", "--diff-filter=AM", "--", CASK).split()
    return [git(tap, "show", f"{commit}:{CASK}") for commit in commits]


def downloadable(version: str) -> bool:
    request = urllib.request.Request(IMAGE.format(version), method="HEAD", headers={"User-Agent": "install-tests"})
    try:
        with urllib.request.urlopen(request, timeout=30):
            return True
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return False
        raise


def candidates(casks: list[str], version: str) -> list[tuple[str, list[str]]]:
    """Versions below `version` with their two checksums, newest first; casks of the old file names are left out."""
    found: dict[str, list[str]] = {}
    for cask in casks:
        versions, checksums = cask_versions(cask), SHA256.findall(cask)
        if FILE not in cask or len(versions) != 1 or len(checksums) != 2:
            continue
        if version_key(versions[0]) < version_key(version):
            found.setdefault(versions[0], checksums)
    return sorted(found.items(), key=lambda item: version_key(item[0]), reverse=True)


def with_version(cask: str, version: str, checksums: list[str]) -> str:
    old_versions, old_checksums = cask_versions(cask), SHA256.findall(cask)
    if len(old_versions) != 1 or len(old_checksums) != 2:
        raise ValueError("the tested cask does not name one version and two checksums")
    cask = cask.replace(f'version "{old_versions[0]}"', f'version "{version}"')
    replacements = iter(checksums)
    return SHA256.sub(lambda _: f'"{next(replacements)}"', cask)


def main(argv: list[str]) -> int:
    if len(argv) != 5:
        print(__doc__, file=sys.stderr)
        return 2
    tap, tested, version, out = argv[1:]
    for older, checksums in candidates(history(tap), version):
        if downloadable(older):
            Path(out).write_text(with_version(Path(tested).read_text(), older, checksums))
            print(older)
            break
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
