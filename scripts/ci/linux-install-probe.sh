#!/usr/bin/env bash
# Installs a HaexVault Linux package the way a user does and checks that the program starts.
# Runs as root inside a fresh distribution container (desktop-release.yml, job "linux-install"):
#
#   docker run --rm -v "$PWD/scripts/ci:/probe:ro" -v "$PWD/installers:/pkg:ro" fedora:43 \
#     bash /probe/linux-install-probe.sh /pkg/haexvault-<version>-linux-x86_64.rpm
#
# deb: `apt-get install ./file.deb`, rpm: `dnf install ./file.rpm` or `zypper install`, AppImage:
# extracted and started from there (a container has no FUSE). The package manager resolves the
# package's declared dependencies from the distribution, so a library the package forgets to
# declare or carry shows up here as it does on a user's machine.
#
# v3.2.2 installed fine and then stopped at start with "error while loading shared libraries:
# libsherpa-onnx-c-api.so", because the program had no path to the libraries the package carried.
set -euo pipefail

file="$1"
log=$(mktemp)

fail() {
  echo "::error::$*"
  exit 1
}

# The distribution's own name and version, so a failure says where it happened.
# shellcheck source=/dev/null
. /etc/os-release
echo "distribution: $PRETTY_NAME"
echo "package: $(basename "$file")"

# The libraries a desktop always has and an AppImage does not carry (see `install_package`).
# dnf and zypper install them by soname, apt by its package names.
install_desktop_base() {
  local sonames=(libasound.so.2 libexpat.so.1 libfontconfig.so.1 libfreetype.so.6 libfribidi.so.0
    libharfbuzz.so.0 libX11.so.6 libX11-xcb.so.1 libxcb.so.1 libdrm.so.2 libgbm.so.1
    libwayland-client.so.0 libGL.so.1 libEGL.so.1)
  if command -v dnf > /dev/null; then
    dnf install -y "${sonames[@]/%/()(64bit)}" || return
  elif command -v zypper > /dev/null; then
    zypper --non-interactive install "${sonames[@]/%/()(64bit)}" || return
  else
    apt-get update -o Acquire::Retries=3 || return
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends libasound2t64 \
      libexpat1 libfontconfig1 libfreetype6 libfribidi0 libharfbuzz0b libx11-6 libx11-xcb1 \
      libxcb1 libdrm2 libgbm1 libwayland-client0 libgl1 libegl1 || return
  fi
}

install_package() {
  case "$file" in
    *.deb)
      apt-get update -o Acquire::Retries=3 || return
      DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends "$file"
      ;;
    *.rpm)
      if command -v dnf > /dev/null; then
        dnf install -y "$file"
      elif command -v zypper > /dev/null; then
        # The release rpm is not signed yet; the repository spec signs it.
        zypper --non-interactive install --allow-unsigned-rpm "$file"
      else
        fail "no dnf and no zypper in $PRETTY_NAME"
      fi
      ;;
    *.AppImage)
      # The AppImage carries its libraries itself, except what AppImages leave to the host by
      # design (linuxdeploy's excludelist): sound, fonts, X11/Wayland and the graphics drivers.
      # Every desktop has them, a bare container none, so they are installed first; anything
      # else missing afterwards is the AppImage's fault.
      install_desktop_base || return
      cp "$file" /tmp/haexvault.AppImage
      chmod +x /tmp/haexvault.AppImage
      (cd /tmp && ./haexvault.AppImage --appimage-extract > /dev/null)
      ;;
    *) fail "unknown package type: $file" ;;
  esac
}

if ! install_package > "$log" 2>&1; then
  cat "$log"
  fail "installing $(basename "$file") on $PRETTY_NAME failed (install log above)"
fi
tail -n 5 "$log"

case "$file" in
  *.AppImage)
    program=/tmp/squashfs-root/usr/bin/haex
    start=(/tmp/squashfs-root/AppRun)
    ;;
  *)
    program=/usr/bin/haex
    start=("$program")
    ;;
esac
[ -x "$program" ] || fail "the package installed no $program"

# Every library the program needs must resolve from the installed package and the dependencies it
# declares; `ldd` lists what the loader would not find.
if ! libraries=$(ldd "$program" 2>&1); then
  echo "$libraries"
  fail "ldd could not check $program on $PRETTY_NAME"
fi
missing=$(grep 'not found' <<< "$libraries" || true)
if [ -n "$missing" ]; then
  echo "$libraries"
  fail "$program on $PRETTY_NAME misses: $(tr -s ' \t\n' ' ' <<< "$missing")"
fi
echo "dynamic section of $program:"
# `readelf` is not on every image; `ldd` above already proved the libraries resolve.
if command -v readelf > /dev/null; then readelf -d "$program" | grep -E 'RPATH|RUNPATH' || true; fi

# Starts the program without a window: `--mcp-agent` without the agent's slug runs `main` and stops
# at once with "missing the agent's slug" (src-tauri/src/mcp_server/helper.rs). The loader errors
# ("error while loading shared libraries", "symbol lookup error") come before `main` and never
# print that line.
status=0
output=$(timeout 60 "${start[@]}" --mcp-agent < /dev/null 2>&1) || status=$?
echo "start: exit $status"
echo "$output"
grep -q "missing the agent's slug" <<< "$output" \
  || fail "$(basename "$file") on $PRETTY_NAME did not start (exit $status): $(head -n 3 <<< "$output")"
[[ $status -eq 1 ]] \
  || fail "$(basename "$file") exited with status $status after the expected startup diagnostic"
echo "OK: $(basename "$file") installs and starts on $PRETTY_NAME"
