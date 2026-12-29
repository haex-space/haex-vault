#!/usr/bin/env bash
# Installs HaexVault on a Mac the way a user does and checks that the program starts (spec 124,
# contracts/install-probes.md).
#
#   macos-install-probe.sh --dmg <haexvault-<version>-macos-<arch>.dmg> [--rosetta]
#   macos-install-probe.sh --homebrew <commands> --version <expected> [--cask <candidate cask>] [--rosetta]
#
# --dmg opens the disk image, copies HaexVault.app into a fresh Applications folder and closes the
# image, as a user drags the app over. --homebrew runs the install page's commands (<commands> is the
# folder scripts/ci/install_commands.py wrote), then installs the release before from the tap's history
# and runs the page's update command. With --cask the tap's cask is replaced by that file first: the
# cask of a release that is not published yet.
#
# A downloaded file carries `com.apple.quarantine`, and Gatekeeper then refuses the unsigned app until
# the person allows it ("Open Anyway"); the probe reports the attribute and removes it, which is that
# step (research R6). The start check runs the bundle's program with `--mcp-agent` and no slug: `main`
# prints "missing the agent's slug" and ends (src-tauri/src/mcp_server/helper.rs). `--rosetta` runs an
# x86_64 file through Rosetta 2 on an Apple Silicon machine (research R5) and says so. Homebrew for Apple
# Silicon installs no Intel cask, so there the probe lets Homebrew fetch and verify the cask's Intel file
# and tests that file like --dmg.
#
# The Mac's own bash is 3.2: no empty arrays under `set -u`, no `mapfile`.
set -euo pipefail

fail() {
  echo "::error::$*"
  exit 1
}

usage="usage: macos-install-probe.sh --dmg <file.dmg> | --homebrew <commands> --version <v> [--cask <file>] [--rosetta]"
dmg="" commands="" expected="" cask="" rosetta=false
while [ $# -gt 0 ]; do
  case "$1" in
    --dmg) dmg="$2"; shift 2 ;;
    --homebrew) commands="$2"; shift 2 ;;
    --version) expected="$2"; shift 2 ;;
    --cask) cask="$2"; shift 2 ;;
    --rosetta) rosetta=true; shift ;;
    *) fail "$usage" ;;
  esac
done

work=$(mktemp -d)
macos="macOS $(sw_vers -productVersion)"
echo "system: $macos ($(sw_vers -buildVersion)) on $(uname -m)"

# Every step prints to the log; the log is shown whole when one fails.
step() { # <what> <command...>
  local what="$1"
  shift
  echo "== $what"
  if ! "$@" > "$work/step.log" 2>&1; then
    cat "$work/step.log"
    fail "$what failed on $macos (log above)"
  fi
  tail -n 5 "$work/step.log"
}

# The start with `--mcp-agent` ends before any window exists, so the app is also started as a user
# does. It must still run after 30 s, with a new WebKit process for its window.
check_window() { # <what is under test> <command...>
  local name="$1" before new pid
  shift
  before=$(pgrep -f com.apple.WebKit.WebContent || true)
  "$@" > "$work/app.log" 2>&1 < /dev/null &
  pid=$!
  sleep 30
  if ! kill -0 "$pid" 2> /dev/null; then
    cat "$work/app.log"
    fail "$name ended within 30 s on $macos"
  fi
  new=$(pgrep -f com.apple.WebKit.WebContent | grep -vxF "$before" || true)
  kill "$pid"
  wait "$pid" 2> /dev/null || true
  if [ -z "$new" ]; then
    cat "$work/app.log"
    fail "$name runs on $macos, but no WebKit web process does"
  fi
}

check_app() { # <app> <what is under test>
  local app="$1" name="$2" executable version program status output
  executable=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$app/Contents/Info.plist")
  version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
  program="$app/Contents/MacOS/$executable"
  [ -x "$program" ] || fail "$app has no program $executable"
  echo "program: $executable $version, $(file -b "$program")"
  if [ -n "$expected" ] && [ "$version" != "$expected" ]; then
    fail "$name: the app is version $version, expected $expected"
  fi

  if xattr -p com.apple.quarantine "$app" > /dev/null 2>&1; then
    echo "quarantine: set (Gatekeeper asks before the first start); removed as 'Open Anyway' does"
    xattr -dr com.apple.quarantine "$app"
  else
    echo "quarantine: not set (the file did not come through a browser)"
  fi

  local start=("$program")
  if [ "$rosetta" = true ]; then
    if ! arch -x86_64 /usr/bin/true 2> /dev/null; then
      step "installing Rosetta 2" softwareupdate --install-rosetta --agree-to-license
    fi
    start=(arch -x86_64 "$program")
    echo "emulation: Rosetta 2 runs the x86_64 program"
  fi

  status=0
  # `timeout` is not part of macOS; perl's alarm ends a hanging start (exit 142). Rosetta translates the
  # whole program before its first start, which took 36 to 49 s on GitHub's machines and once over 60 s.
  local began=$SECONDS
  output=$(perl -e 'alarm 240; exec @ARGV' "${start[@]}" --mcp-agent < /dev/null 2>&1) || status=$?
  echo "start: exit $status after $((SECONDS - began)) s"
  echo "$output"
  grep -q "missing the agent's slug" <<< "$output" \
    || fail "$name did not start on $macos (exit $status): $(head -n 3 <<< "$output")"
  [[ $status -eq 1 ]] \
    || fail "$name exited with status $status after the expected startup diagnostic"
  check_window "$name" "${start[@]}"
  echo "OK: $name installs, starts and opens its window on $macos$([ "$rosetta" = true ] && echo ' under Rosetta 2')"
}

# --- Disk image --------------------------------------------------------------------------------------

check_dmg() { # <file> <what is under test>
  local mount="$work/mount" applications="$work/Applications" apps app
  mkdir -p "$mount" "$applications"
  step "opening $(basename "$1")" hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$1"
  apps=("$mount"/*.app)
  if [ "${#apps[@]}" -ne 1 ] || [ ! -d "${apps[0]}" ]; then
    ls -la "$mount"
    hdiutil detach "$mount" -quiet || true
    fail "$2 holds no single app (found: ${apps[*]})"
  fi
  app="$applications/$(basename "${apps[0]}")"
  ditto "${apps[0]}" "$app"
  hdiutil detach "$mount" -quiet
  echo "app: $(basename "$app")"
  check_app "$app" "$2"
}

# --- Homebrew ----------------------------------------------------------------------------------------

tap=haex-space/vault
token=haex-vault

run_commands() { # <file>
  echo "+ $(basename "$1"):"
  sed 's/^/    /' "$1"
  bash -e -o pipefail "$1" < /dev/null
}

cask_version() { # <cask file>
  sed -n 's/^ *version "\([^"]*\)".*/\1/p' "$1"
}

check_homebrew() {
  local name="Homebrew cask $expected" app=/Applications/HaexVault.app folder installed previous
  [ -f "$commands/install-stable.sh" ] && [ -n "$expected" ] || fail "$usage"
  # The tap stays as this probe sets it: an automatic update would fetch the published cask again.
  export HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1 HOMEBREW_NO_ENV_HINTS=1
  echo "homebrew: $(brew --version | head -n 1)"
  step "adding the tap" brew tap "$tap"
  folder=$(brew --repository "$tap")
  if [ -n "$cask" ]; then
    echo "cask under test: $cask instead of the tap's $(cask_version "$folder/Casks/$token.rb")"
  else
    cask="$work/published.rb"
    cp "$folder/Casks/$token.rb" "$cask"
  fi
  [ "$(cask_version "$cask")" = "$expected" ] \
    || fail "$name: the cask names version $(cask_version "$cask")"
  cp "$cask" "$folder/Casks/$token.rb"

  if [ "$rosetta" = true ]; then
    local files
    # Homebrew 6 and later load a cask of a foreign tap only when it is trusted. `brew install` with
    # the full name, as on the page, trusts it by itself; `brew fetch` does not.
    step "trusting the cask" brew trust --cask "$tap/$token"
    step "fetching the cask's Intel file" brew fetch --cask --arch=intel --force "$tap/$token"
    files=("$(brew --cache)"/downloads/*--"haexvault-$expected-macos-x86_64.dmg")
    [ -f "${files[0]}" ] || { ls -la "$(brew --cache)/downloads"; fail "$name: Homebrew fetched no Intel disk image"; }
    check_dmg "${files[0]}" "$name (Intel file)"
    return
  fi

  step "the page's install commands" run_commands "$commands/install-stable.sh"
  [ -d "$app" ] || fail "$name: the install left no $app"
  check_app "$app" "$name"

  previous="$work/previous.rb"
  python3 "$(dirname "$0")/previous_cask.py" "$folder" "$cask" "$expected" "$previous"
  if [ ! -f "$previous" ]; then
    fail "$name: the tap's history names no earlier version with a downloadable file to update from"
  fi
  step "removing the app again" brew uninstall --cask "$token"
  cp "$previous" "$folder/Casks/$token.rb"
  step "installing $(cask_version "$previous")" brew install --cask "$tap/$token"
  cp "$cask" "$folder/Casks/$token.rb"
  step "the page's update command" run_commands "$commands/update.sh"
  installed=$(brew list --cask --versions "$token")
  echo "installed after the update: $installed"
  [ "$installed" = "$token $expected" ] || fail "$name: after the update Homebrew has '$installed'"
  check_app "$app" "$name (update from $(cask_version "$previous"))"
}

if [ -n "$commands" ]; then
  check_homebrew
elif [ -f "$dmg" ]; then
  echo "file: $(basename "$dmg")"
  check_dmg "$dmg" "$(basename "$dmg")"
else
  fail "$usage"
fi
