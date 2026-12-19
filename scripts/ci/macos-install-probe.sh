#!/usr/bin/env bash
# Installs HaexVault on a Mac the way a user does and checks that the program starts (spec 124,
# contracts/install-probes.md).
#
#   macos-install-probe.sh --dmg <haexvault-<version>-macos-<arch>.dmg> [--rosetta]
#
# Opens the disk image, copies HaexVault.app into a fresh Applications folder and closes the image,
# as a user drags the app over. A downloaded file carries `com.apple.quarantine`, and Gatekeeper
# then refuses the unsigned app until the person allows it ("Open Anyway"); the probe reports the
# attribute and removes it, which is that step (research R6). The start check runs the bundle's
# program with `--mcp-agent` and no slug: `main` prints "missing the agent's slug" and ends
# (src-tauri/src/mcp_server/helper.rs). `--rosetta` runs an x86_64 file through Rosetta 2 on an
# Apple Silicon machine (research R5) and says so.
set -euo pipefail

fail() {
  echo "::error::$*"
  exit 1
}

mode="${1:-}"
file="${2:-}"
rosetta=false
[ "${3:-}" = --rosetta ] && rosetta=true
[ "$mode" = --dmg ] && [ -f "$file" ] || fail "usage: macos-install-probe.sh --dmg <file.dmg> [--rosetta]"

name=$(basename "$file")
echo "system: macOS $(sw_vers -productVersion) ($(sw_vers -buildVersion)) on $(uname -m)"
echo "file: $name"

work=$(mktemp -d)
mount="$work/mount"
applications="$work/Applications"
mkdir -p "$mount" "$applications"

if ! hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$file" > "$work/attach.log" 2>&1; then
  cat "$work/attach.log"
  fail "$name does not open as a disk image"
fi
apps=("$mount"/*.app)
if [ "${#apps[@]}" -ne 1 ] || [ ! -d "${apps[0]}" ]; then
  ls -la "$mount"
  hdiutil detach "$mount" -quiet || true
  fail "$name holds no single app (found: ${apps[*]})"
fi
ditto "${apps[0]}" "$applications/$(basename "${apps[0]}")"
hdiutil detach "$mount" -quiet
app="$applications/$(basename "${apps[0]}")"
echo "app: $(basename "$app")"

executable=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$app/Contents/Info.plist")
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
program="$app/Contents/MacOS/$executable"
[ -x "$program" ] || fail "$app has no program $executable"
echo "program: $executable $version, $(file -b "$program")"

if xattr -p com.apple.quarantine "$app" > /dev/null 2>&1; then
  echo "quarantine: set (Gatekeeper asks before the first start); removed as 'Open Anyway' does"
  xattr -dr com.apple.quarantine "$app"
else
  echo "quarantine: not set (the file did not come through a browser)"
fi

start=("$program")
if [ "$rosetta" = true ]; then
  if ! arch -x86_64 /usr/bin/true 2> /dev/null; then
    echo "installing Rosetta 2"
    softwareupdate --install-rosetta --agree-to-license > "$work/rosetta.log" 2>&1 \
      || { cat "$work/rosetta.log"; fail "Rosetta 2 could not be installed"; }
  fi
  start=(arch -x86_64 "$program")
  echo "emulation: Rosetta 2 runs the x86_64 program"
fi

status=0
# `timeout` is not part of macOS; perl's alarm ends a hanging start after 60 s.
output=$(perl -e 'alarm 60; exec @ARGV' "${start[@]}" --mcp-agent < /dev/null 2>&1) || status=$?
echo "start: exit $status"
echo "$output"
grep -q "missing the agent's slug" <<< "$output" \
  || fail "$name did not start on macOS $(sw_vers -productVersion) (exit $status): $(head -n 3 <<< "$output")"
[[ $status -eq 1 ]] \
  || fail "$name exited with status $status after the expected startup diagnostic"
echo "OK: $name installs and starts on macOS $(sw_vers -productVersion)$([ "$rosetta" = true ] && echo ' under Rosetta 2')"
