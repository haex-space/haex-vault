#!/usr/bin/env bash
# Installs a signed HaexVault APK on the running emulator the way a user does and checks that the
# app starts (spec 124, contracts/install-probes.md).
#
#   android-install-probe.sh <haexvault-<version>-<abi>.apk> [--update-from <previous.apk>] [--translated]
#
# With --update-from the previous release is installed first and the APK must install over it as
# an update (same signing certificate, higher versionCode), as a user's phone receives it.
# --translated: the APK's ABI is not the emulator's, the system translates it (research R5). The
# translators of Android 11 to 15 all crash in the constructor of libonnxruntime.so, which reads the
# CPU from /proc/cpuinfo. The linker runs constructors only after it found every library, so this one
# crash is accepted: a missing library or any other crash still fails.
#
# Start check: `am start` of the main activity; for 15 s the app's process must not die, and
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
  previous_version_code=$(package_field versionCode)
  echo "installed previous: $(package_field versionName) (versionCode $previous_version_code)"
fi

if ! output=$(adb install -r "$apk" 2>&1); then
  echo "$output"
  fail "$name does not install${previous:+ over $(basename "$previous")}: $(tail -n 1 <<< "$output")"
fi
echo "$output"
version=$(package_field versionName)
version_code=$(package_field versionCode)
first=$(package_field firstInstallTime --line)
last=$(package_field lastUpdateTime --line)
echo "installed: $version (versionCode $version_code), primary ABI $(package_field primaryCpuAbi)"
echo "firstInstallTime=$first lastUpdateTime=$last"
if [ -n "$previous" ]; then
  [[ "$version_code" =~ ^[0-9]+$ ]] || fail "$name has no numeric versionCode"
  [[ "$previous_version_code" =~ ^[0-9]+$ ]] || fail "the previous APK has no numeric versionCode"
  if (( version_code <= previous_version_code )); then
    fail "$name is not a forward update (versionCode $version_code, previous $previous_version_code)"
  fi
fi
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
# A native crash is no FATAL EXCEPTION, and Android may start the app again right away: a living
# process alone proves nothing, so any death of the app since the start counts.
died=$(grep -E "ActivityManager: Process $package \(pid [0-9]+\) has died" "$logcat" || true)
if [ -n "$died" ] || [ -z "$pid" ]; then
  native=$(grep -E " F (libc|DEBUG) " "$logcat" || true)
  echo "${died:-no process of $package}"
  grep -E "Fatal signal|Cause:|backtrace:|#[0-9]+ pc" <<< "$native" | head -n 40 || true
  [ "$(grep -c . <<< "$died")" -le 1 ] || fail "$name died more than once within 15 s"
  crash_pid=$(sed -nE "s/.*ActivityManager: Process $package \\(pid ([0-9]+)\\) has died.*/\\1/p" <<< "$died" | tail -n 1)
  translated_crash=""
  if [ -n "$crash_pid" ]; then
    # The crash report of this pid only, without the lines other processes log in between. libc
    # writes "... in tid N (<name>), pid N (<name>)".
    translated_crash=$(awk -v pid="$crash_pid" '
      /Fatal signal/ { capturing = index($0, ", pid " pid " (") > 0 }
      capturing
    ' <<< "$native")
  fi
  # See --translated above. Only the documented null dereference from this app's own crash may
  # pass: match its PID, signal, fault, process identity and both constructor frames together.
  if [ "$translated" = true ] \
    && grep -q 'Fatal signal 11 (SIGSEGV)' <<< "$translated_crash" \
    && grep -q 'code 1 (SEGV_MAPERR)' <<< "$translated_crash" \
    && grep -q 'Cause: null pointer dereference' <<< "$translated_crash" \
    && grep -Fq ">>> $package <<<" <<< "$translated_crash" \
    && grep -q 'libonnxruntime.so' <<< "$translated_crash" \
    && grep -q 'call_constructors' <<< "$translated_crash"; then
    echo "::notice::$name: installed${previous:+ as an update}, every native library was found; the start ends in the translator (libonnxruntime.so's CPU detection), so it is not covered here"
    exit 0
  fi
  fail "$name started, but its process died within 15 s"
fi
echo "running: pid $pid$([ "$translated" = true ] && echo ', translated by the system')"
adb shell am force-stop "$package"
echo "OK: $name installs${previous:+ as an update} and starts on the emulator"
