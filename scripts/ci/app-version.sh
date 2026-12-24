#!/usr/bin/env bash
# Prints the app version, the one every installer, APK and release is named after (spec 124, R10).
#
#   scripts/ci/app-version.sh                 # the version
#   scripts/ci/app-version.sh --tag v3.2.3    # the version, and fails unless the tag is v<version>
#
# Fails when src-tauri/tauri.conf.json and src-tauri/Cargo.toml disagree: the Cargo version is the
# one the binary reports, the Tauri version the one the installers and the Android versionCode take.
# Called by release.yml, desktop-release.yml and android-release.yml.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)

version=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["version"])' \
  "$root/src-tauri/tauri.conf.json")
cargo_version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/src-tauri/Cargo.toml" | head -n 1)

if [ "$version" != "$cargo_version" ]; then
  echo "::error::src-tauri/tauri.conf.json says $version, src-tauri/Cargo.toml says $cargo_version" >&2
  exit 1
fi

if [ "${1:-}" = --tag ]; then
  tag="${2:?usage: app-version.sh [--tag <tag>]}"
  if [ "$tag" != "v$version" ]; then
    echo "::error::tag $tag does not match version $version in src-tauri/tauri.conf.json" >&2
    exit 1
  fi
fi

echo "$version"
