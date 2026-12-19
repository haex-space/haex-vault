#!/usr/bin/env bash
# Installs a signed HaexVault APK on the running emulator the way a user does and checks that the
# app starts (spec 124, contracts/install-probes.md).
#
#   android-install-probe.sh <haexvault-<version>-<abi>.apk> [--update-from <previous.apk>] [--translated]
#
# With --update-from the previous release is installed first and the APK must install over it as
# an update (same signing certificate, higher versionCode), as a user's phone receives it.
# --translated: the APK's ABI is not the emulator's, the system translates it (research R5); the
# probe prints the ABI the app ran under either way.
#
# Start check: `am start` of the main activity; after 15 s the app's process must be alive and
# logcat must hold no FATAL EXCEPTION of the package. A release APK refuses `run-as`, so the
# probe cannot look into the app's data. One script, because the emulator action runs every line of
# its `script:` in a shell of its own. Logcat is saved to $RUNNER_TEMP/android-install-logcat.txt.
set -euo pipefail

package=space.haex.vault
apk=""
previous=""
translated=false
while [ $# -gt 0 ]; do
  case "$1" in
    --update-from) previous="$2"; shift 2 ;;
    --translated) translated=true; shift ;;
    *) apk="$1"; shift ;;
  esac
done

fail() {
  echo "::error::$*"
  # Keep the device's log for the failure material, whatever step failed.
  adb logcat -d > "$logcat" 2> /dev/null || true
  exit 1
}

logcat="${RUNNER_TEMP:-/tmp}/android-install-logcat.txt"
[ -f "$apk" ] || fail "usage: android-install-probe.sh <file.apk> [--update-from <previous.apk>] [--translated]"
name=$(basename "$apk")

echo "device: Android $(adb shell getprop ro.build.version.release | tr -d '\r') (API $(adb shell getprop ro.build.version.sdk | tr -d '\r')), ABIs $(adb shell getprop ro.product.cpu.abilist | tr -d '\r')"
echo "file: $name"

# One field of `dumpsys package`: up to the next space (versionCode shares its line with minSdk and
# targetSdk), or with --line up to the line's end (the install times hold a space: "2026-12-19 21:54:44").
package_field() {
  local value='[^ ]*'
  [ "${2:-}" = --line ] && value='.*'
  adb shell dumpsys package "$package" | tr -d '\r' | sed -n "s/^ *$1=\($value\)\$/\1/p; s/^ *$1=\($value\) .*/\1/p" | head -n 1
}

adb uninstall "$package" > /dev/null 2>&1 || true

if [ -n "$previous" ]; then
  echo "previous: $(basename "$previous")"
  adb install "$previous" || fail "the previous release $(basename "$previous") does not install"
  echo "installed previous: $(package_field versionName) (versionCode $(package_field versionCode))"
fi

if ! output=$(adb install -r "$apk" 2>&1); then
  echo "$output"
  fail "$name does not install${previous:+ over $(basename "$previous")}: $(tail -n 1 <<< "$output")"
fi
echo "$output"
version=$(package_field versionName)
first=$(package_field firstInstallTime --line)
last=$(package_field lastUpdateTime --line)
echo "installed: $version (versionCode $(package_field versionCode)), primary ABI $(package_field primaryCpuAbi)"
echo "firstInstallTime=$first lastUpdateTime=$last"
if [ -n "$previous" ] && [ "$first" = "$last" ]; then
  fail "$name replaced the previous release as a fresh install, not as an update"
fi

adb logcat -c
adb shell am start -W -n "$package/.MainActivity" || fail "the main activity of $name does not start"
sleep 15
pid=$(adb shell pidof "$package" | tr -d '\r' || true)
adb logcat -d > "$logcat" || true

crash=$(grep -A 20 "FATAL EXCEPTION" "$logcat" | grep -B 1 -A 20 "Process: $package" || true)
if [ -n "$crash" ]; then
  echo "$crash"
  fail "$name crashed at start (logcat above, whole log in the failure material)"
fi
if [ -z "$pid" ]; then
  grep -i -E "$package|AndroidRuntime|libc|DEBUG" "$logcat" | tail -n 60 || true
  fail "$name started, but its process was gone after 15 s"
fi
abi=$(adb shell cat "/proc/$pid/maps" | tr -d '\r' | grep -o -m 1 -E 'lib/(arm64|x86_64)' || true)
echo "running: pid $pid, native code from ${abi:-unknown}$([ "$translated" = true ] && echo ', translated by the system')"
adb shell am force-stop "$package"
echo "OK: $name installs${previous:+ as an update} and starts on the emulator"
