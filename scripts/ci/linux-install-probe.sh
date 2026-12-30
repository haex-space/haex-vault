#!/usr/bin/env bash
# Installs a HaexVault Linux package the way a user does and checks that the program starts.
# Runs as root inside a fresh distribution container (desktop-release.yml, job "linux-install"):
#
#   docker run --rm -v "$PWD/scripts/ci:/probe:ro" -v "$PWD/installers:/pkg:ro" fedora:43 \
#     bash /probe/linux-install-probe.sh /pkg/haexvault-<version>-linux-x86_64.rpm
#
# or runs one repository method with the commands of the install page (spec 124,
# contracts/install-probes.md); <commands> is the folder scripts/ci/install_commands.py wrote:
#
#   linux-install-probe.sh --method <apt|dnf|zypper|pacman> --channel <stable|candidate> \
#     --version <expected> --commands <folder> [--update-from <version>]
#
# deb: `apt-get install ./file.deb`, rpm: `dnf install ./file.rpm` or `zypper install`, AppImage:
# extracted and started from there (a container has no FUSE). The package manager resolves the
# package's declared dependencies from the distribution, so a library the package forgets to
# declare or carry shows up here as it does on a user's machine.
#
# v3.2.2 installed fine and then stopped at start with "error while loading shared libraries:
# libsherpa-onnx-c-api.so", because the program had no path to the libraries the package carried.
#
# The repository mode answers the package manager's questions as a user who accepts the default or
# says yes; the commands themselves stay as the page shows them. Without --update-from it installs from
# the channel. With it, the machine first has that earlier version from the stable repository, is
# pointed to the channel, and runs the page's update command.
set -euo pipefail

file="" method="" channel="" expected="" commands="" previous=""
while [ $# -gt 0 ]; do
  case "$1" in
    --method) method="$2"; shift 2 ;;
    --channel) channel="$2"; shift 2 ;;
    --version) expected="$2"; shift 2 ;;
    --commands) commands="$2"; shift 2 ;;
    --update-from) previous="$2"; shift 2 ;;
    *) file="$1"; shift ;;
  esac
done
log=$(mktemp)

fail() {
  echo "::error::$*"
  exit 1
}

# The distribution's own name and version, so a failure says where it happened.
# shellcheck source=/dev/null
. /etc/os-release
echo "distribution: $PRETTY_NAME"
if [ -n "$method" ]; then
  [ -f "$commands/install-$channel.sh" ] && [ -n "$expected" ] \
    || fail "--method $method needs --version, --commands and a --channel its commands exist for"
  case "$method" in
    apt | dnf | zypper | pacman) ;;
    *) fail "unknown repository method: $method" ;;
  esac
  subject="$method ($channel${previous:+, update from $previous})"
else
  [ -f "$file" ] || fail "no such package: $file"
  subject=$(basename "$file")
fi
echo "under test: $subject"

# The libraries a desktop always has and an AppImage does not carry (see `install_package`).
# dnf and zypper install them by soname, apt by its package names.
install_desktop_base() {
  local sonames=(libasound.so.2 libpipewire-0.3.so.0 libxkbcommon.so.0 libexpat.so.1 libfontconfig.so.1 libfreetype.so.6 libfribidi.so.0
    libharfbuzz.so.0 libX11.so.6 libX11-xcb.so.1 libxcb.so.1 libdrm.so.2 libgbm.so.1
    libwayland-client.so.0 libGL.so.1 libEGL.so.1 libGLESv2.so.2)
  if command -v dnf > /dev/null; then
    dnf install -y "${sonames[@]/%/()(64bit)}" || return
  elif command -v zypper > /dev/null; then
    zypper --non-interactive install "${sonames[@]/%/()(64bit)}" || return
  else
    apt-get update -o Acquire::Retries=3 || return
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends libasound2t64 libpipewire-0.3-0t64 libxkbcommon0 \
      libexpat1 libfontconfig1 libfreetype6 libfribidi0 libharfbuzz0b libx11-6 libx11-xcb1 \
      libxcb1 libdrm2 libgbm1 libwayland-client0 libgl1 libegl1 libgles2 || return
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

# --- Repository methods --------------------------------------------------------------------------

# RHEL and its rebuilds; Fedora leaves the macro empty.
is_rhel() { [ -n "$(rpm -E '%{?rhel}')" ]; }

# What a desktop installation of the distribution has and its container image lacks, and nothing the
# package itself needs: that has to come from the package's own dependencies.
prepare_system() {
  case "$method" in
    apt)
      apt-get update -o Acquire::Retries=3 || return
      DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends sudo curl ca-certificates || return
      # No terminal for debconf's questions; packages take their defaults.
      echo 'debconf debconf/frontend select Noninteractive' | debconf-set-selections
      ;;
    dnf)
      dnf install -y sudo || return
      if is_rhel; then dnf install -y /usr/bin/script; fi
      ;;
    zypper) zypper --non-interactive install sudo ;;
    pacman)
      # An installed Arch has a pacman keyring with a local signing key, the image ships without one.
      pacman-key --init && pacman-key --populate archlinux && pacman -Syu --noconfirm sudo
      ;;
  esac
}

# Runs a file of page commands, stopping at the first that fails. The answers come through standard
# input: "y" where the default is no or a question has no default, an empty line (the default) for
# pacman, which asks for a number when several packages provide a dependency. zypper, and dnf 4 (RHEL)
# when it imports a signing key, refuse answers that do not come from a terminal, so they get one, with an answer every second until the commands end
# (`script` does not stop while its input goes on, and does not pass the commands' status on).
run_commands() { # <file>
  local answer=y
  [ "$method" = pacman ] && answer=""
  echo "+ $(basename "$1"):"
  sed 's/^/    /' "$1"
  if [ "$method" = zypper ] || { [ "$method" = dnf ] && is_rhel; }; then
    local result
    result=$(mktemp -u)
    TERM=dumb script -qc "stty -echo; bash -e -o pipefail '$1'; echo \$? > '$result'" /dev/null \
      < <(while [ ! -e "$result" ]; do echo y; sleep 1; done)
    return "$(< "$result")"
  else
    bash -e -o pipefail "$1" < <(yes "$answer")
  fi
}

installed_version() {
  case "$method" in
    apt) dpkg-query -W -f '${Version}' haex-vault ;;
    dnf | zypper) rpm -q --qf '%{VERSION}' haex-vault ;;
    pacman) pacman -Q haex-vault | sed -E 's/^[^ ]+ //; s/-[^-]+$//' ;;
  esac
}

require_version() { # <version> <after what>
  local version
  version=$(installed_version) || fail "$subject: haex-vault is not installed after $2"
  echo "installed after $2: haex-vault $version"
  [ "$version" = "$1" ] || fail "$subject: version $version is installed after $2, expected $1"
}

# The stable repository already offers the newer version once it is published, so the earlier one is
# installed by its number.
install_previous() {
  case "$method" in
    apt) apt-get install -y --allow-downgrades "haex-vault=$previous" ;;
    dnf) dnf downgrade -y "haex-vault-$previous" ;;
    zypper) zypper --non-interactive install --oldpackage "haex-vault=$previous" ;;
    pacman)
      # The database names only the newest package; the earlier files stay beside it.
      pacman -U --noconfirm "https://arch.haex.space/x86_64/haex-vault-$previous-1-x86_64.pkg.tar.zst"
      ;;
  esac
}

# Points the machine to the candidate channel by the method's own replacements. zypper writes its
# repository file itself, so there only the address, the text's first word, is found.
switch_to_candidate() {
  local config from to content
  case "$method" in
    apt) config=/etc/apt/sources.list.d/haex-vault.list ;;
    dnf) config=/etc/yum.repos.d/haex-vault.repo ;;
    zypper) config=/etc/zypp/repos.d/haex-vault.repo ;;
    pacman) config=/etc/pacman.conf ;;
  esac
  while IFS=$'\t' read -r from to; do
    content=$(< "$config")
    if [[ "$content" != *"$from"* ]]; then
      from=${from%% *} to=${to%% *}
    fi
    [[ "$content" == *"$from"* ]] || { cat "$config"; fail "$subject: $config does not name $from"; }
    printf '%s\n' "${content//"$from"/"$to"}" > "$config"
  done < "$commands/candidate.tsv"
  echo "switched to the candidate channel: $(grep -h candidate "$config")"
}

# The key the machine trusts must be the one whose fingerprint the page shows (FR-008).
check_trusted_key() {
  local shown
  shown=$(sed -n 's/.*--lsign-key \([0-9A-F]\{40\}\).*/\1/p' "$commands/install-$channel.sh")
  [ -n "$shown" ] || return 0
  pacman-key --finger "$shown" | tr -d ' ' | grep -q "$shown" \
    || fail "$subject: the imported key is not $shown, which the page shows"
  echo "trusted key: $shown, as the page shows"
}

# Every step prints to the log; the log is shown whole when one fails.
step() { # <what> <command...>
  local what="$1"
  shift
  echo "== $what"
  if ! "$@" > "$log" 2>&1; then
    cat "$log"
    fail "$subject on $PRETTY_NAME: $what failed (log above)"
  fi
  tail -n 5 "$log"
}

install_from_repository() {
  step "preparing the system" prepare_system
  if [ -z "$previous" ]; then
    step "the page's install commands" run_commands "$commands/install-$channel.sh"
    require_version "$expected" "the install"
  else
    step "the page's install commands (stable)" run_commands "$commands/install-stable.sh"
    if [ "$(installed_version)" != "$previous" ]; then
      step "going back to $previous" install_previous
    fi
    require_version "$previous" "the first install"
    if [ "$channel" = candidate ]; then switch_to_candidate; fi
    step "the page's update command" run_commands "$commands/update.sh"
    require_version "$expected" "the update"
  fi
  if [ "$method" = pacman ]; then check_trusted_key; fi
}

# A display without a screen. It comes after the library checks, so that what it pulls in cannot hide a
# library the package misses there. RHEL 10 has no Xvfb; EPEL, which the package needs anyway, has weston.
install_display() {
  if command -v apt-get > /dev/null; then
    apt-get update -o Acquire::Retries=3 || return
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends xvfb dbus
  elif command -v zypper > /dev/null; then
    zypper --non-interactive install xorg-x11-server-Xvfb dbus-1-daemon
  elif command -v pacman > /dev/null; then
    pacman -S --noconfirm --needed xorg-server-xvfb dbus
  else
    local server=xorg-x11-server-Xvfb
    local repos=()
    if is_rhel; then server=weston repos=(--enablerepo=crb); fi
    dnf install -y "${repos[@]}" "$server" /usr/bin/dbus-run-session /usr/bin/dbus-daemon
  fi
}

if [ -n "$method" ]; then
  install_from_repository
else
  step "installing $subject" install_package
fi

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
  || fail "$subject on $PRETTY_NAME did not start (exit $status): $(head -n 3 <<< "$output")"
[[ $status -eq 1 ]] \
  || fail "$subject exited with status $status after the expected startup diagnostic"

# That start ends before any window exists, so the app is also started as a user does. It must still
# run after 30 s, with the WebKit process that draws its window.
step "installing a display" install_display
chmod -R a+rX /tmp
useradd -m probe
cat > /tmp/session.sh <<'SESSION'
export HOME=/home/probe XDG_RUNTIME_DIR=/home/probe/run
mkdir -m 700 "$XDG_RUNTIME_DIR"
cd "$HOME"
if command -v Xvfb > /dev/null; then
  Xvfb :99 > display.log 2>&1 &
  export DISPLAY=:99
else
  weston --backend=headless --socket=probe > display.log 2>&1 &
  export WAYLAND_DISPLAY=probe
fi
sleep 3
dbus-run-session -- "$@" > app.log 2>&1 &
app=$!
sleep 30
result=0
if ! kill -0 "$app" 2> /dev/null; then
  echo "the app ended within 30 s"
  result=1
elif ! grep -qs '^WebKitWebProces' /proc/[0-9]*/comm; then
  echo "the app runs, but no WebKit web process does"
  result=1
fi
[ "$result" -eq 0 ] || cat display.log app.log
exit "$result"
SESSION
setpriv --reuid=probe --regid="$(id -g probe)" --init-groups bash /tmp/session.sh "${start[@]}" \
  || fail "$subject on $PRETTY_NAME opens no window (log above)"
echo "OK: $subject installs, starts and opens its window on $PRETTY_NAME"
