#!/usr/bin/env python3
"""Which HaexVault versions an install method serves right now (spec 124,
contracts/candidate-channel.md, "How the tests see that a channel serves a version").

    python3 scripts/ci/install_channel.py wait <method> <channel> <version> <minutes>
    python3 scripts/ci/install_channel.py previous <method> <version>

`wait` asks every 30 s until the channel serves the version; on timeout it fails and prints what the
address served. `previous` prints the newest version below <version> the stable channel still offers,
from which the update test starts (nothing when there is none).

apt, dnf, zypper and pacman read the repository's own metadata, homebrew the tap's cask. The pacman
database names only the newest package, so the APT index, filled from the same releases by the same sync,
gives the older versions; whether the package file is there shows when the probe installs it.
"""

from __future__ import annotations

import gzip
import http.client
import io
import re
import subprocess
import sys
import tarfile
import time
import urllib.error
import urllib.request
import xml.etree.ElementTree as ElementTree

APT = "https://apt.haex.space"
RPM = "https://rpm.haex.space"
ARCH = "https://arch.haex.space"
CASK = "https://raw.githubusercontent.com/haex-space/homebrew-vault/main/Casks/haex-vault.rb"

PACKAGE = "haex-vault"
METHODS = ("apt", "dnf", "zypper", "pacman", "homebrew")
CHANNELS = ("stable", "candidate")
INTERVAL_SECONDS = 30


class NotServed(Exception):
    """The address did not answer with metadata; the text says what it answered."""


# A file that is missing, cut off or half written while the repository is being published: asked again.
# `ElementTree.ParseError` is a `SyntaxError`, `gzip.BadGzipFile` an `OSError`.
UNREADABLE = (
    NotServed,
    OSError,
    EOFError,
    ValueError,
    SyntaxError,
    tarfile.TarError,
    http.client.HTTPException,
    subprocess.CalledProcessError,
)


def fetch(url: str) -> bytes:
    request = urllib.request.Request(url, headers={"Cache-Control": "no-cache", "User-Agent": "install-tests"})
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return response.read()
    except (urllib.error.URLError, OSError) as error:
        raise NotServed(f"{url}: {error}") from error


def decompress(data: bytes) -> bytes:
    if data[:2] == b"\x1f\x8b":
        return gzip.decompress(data)
    if data[:4] == b"\x28\xb5\x2f\xfd":
        # Python has zstd only since 3.14; the runner and every distribution have the program.
        return subprocess.run(["zstd", "-dc"], input=data, stdout=subprocess.PIPE, check=True).stdout
    return data


def apt_versions(packages: str) -> list[str]:
    versions = []
    for stanza in packages.split("\n\n"):
        fields = dict(re.findall(r"^([A-Za-z0-9-]+): (.*)$", stanza, re.MULTILINE))
        if fields.get("Package") == PACKAGE and "Version" in fields:
            versions.append(fields["Version"])
    return versions


def rpm_primary_location(repomd: bytes) -> str:
    for data in ElementTree.fromstring(repomd).findall("{*}data"):
        location = data.find("{*}location")
        if data.get("type") == "primary" and location is not None:
            return location.get("href", "")
    raise NotServed("repodata/repomd.xml names no primary metadata")


def rpm_versions(primary: bytes) -> list[str]:
    versions = []
    for package in ElementTree.fromstring(primary).findall("{*}package"):
        version = package.find("{*}version")
        if package.findtext("{*}name") == PACKAGE and version is not None:
            versions.append(version.get("ver", ""))
    return versions


def pacman_versions(database: bytes) -> list[str]:
    with tarfile.open(fileobj=io.BytesIO(database)) as archive:
        names = {name.split("/")[0] for name in archive.getnames()}
    return [m.group(1) for name in names if (m := re.fullmatch(rf"{PACKAGE}-([^-]+)-[^-]+", name))]


def cask_versions(cask: str) -> list[str]:
    return re.findall(r'^\s*version "([^"]+)"', cask, re.MULTILINE)


def served(method: str, channel: str) -> list[str]:
    """The versions the method's own metadata names, oldest first."""
    below = "" if channel == "stable" else "/candidate"
    if method == "apt":
        versions = apt_versions(fetch(f"{APT}/dists/{channel}/main/binary-amd64/Packages").decode())
    elif method in ("dnf", "zypper"):
        location = rpm_primary_location(fetch(f"{RPM}{below}/repodata/repomd.xml"))
        versions = rpm_versions(decompress(fetch(f"{RPM}{below}/{location}")))
    elif method == "pacman":
        versions = pacman_versions(decompress(fetch(f"{ARCH}{below}/x86_64/{PACKAGE}.db")))
    elif channel == "stable":
        versions = cask_versions(fetch(CASK).decode())
    else:
        raise ValueError("homebrew has no candidate channel, its test renders the cask")
    return sorted(versions, key=version_key)


def version_key(version: str) -> tuple[int, ...]:
    return tuple(int(part) for part in re.findall(r"\d+", version))


def previous(versions: list[str], version: str) -> str:
    """The newest of `versions` below `version`, or an empty text."""
    older = [v for v in versions if version_key(v) < version_key(version)]
    return max(older, key=version_key, default="")


def wait(method: str, channel: str, version: str, minutes: float) -> int:
    deadline = time.monotonic() + minutes * 60
    while True:
        try:
            versions = served(method, channel)
            observed = f"serves {', '.join(versions) or 'no ' + PACKAGE}"
            if version in versions:
                print(f"{method} {channel} {observed}")
                return 0
        except UNREADABLE as error:
            observed = f"did not answer: {error}"
        if time.monotonic() >= deadline:
            print(f"::error::{method} {channel} does not serve {version} after {minutes:g} min; it {observed}")
            return 1
        print(f"{method} {channel} {observed}; waiting for {version}", flush=True)
        time.sleep(min(INTERVAL_SECONDS, max(0.0, deadline - time.monotonic())))


def main(argv: list[str]) -> int:
    action = argv[1] if len(argv) > 1 else ""
    if (action, len(argv)) not in (("wait", 6), ("previous", 4)) or argv[2] not in METHODS:
        print(__doc__, file=sys.stderr)
        return 2
    if action == "wait":
        if argv[3] not in CHANNELS:
            print(f"unknown channel {argv[3]!r}, expected {' or '.join(CHANNELS)}", file=sys.stderr)
            return 2
        return wait(argv[2], argv[3], argv[4], float(argv[5]))
    try:
        versions = served("apt" if argv[2] == "pacman" else argv[2], "stable")
    except UNREADABLE as error:
        print(f"::error::{argv[2]} stable did not answer: {error}", file=sys.stderr)
        return 1
    if not versions:
        # The server fills stable before anything else, so this is no metadata, not a first release.
        print(f"::error::{argv[2]} stable names no {PACKAGE} version", file=sys.stderr)
        return 1
    print(previous(versions, argv[3]))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
