# Contract: the install probes

One probe per platform in `scripts/ci/`. Each starts from a clean system, installs one file or runs one method's
commands, starts the program and judges it. Every probe prints, before it judges: the system (name and version), the
file or method, whether it ran under emulation, the install log's tail, and on failure the whole log and what it
observed (the constitution's "tests carry diagnostics" rule). Exit 0 only on success.

## The start check (research R4)

Desktop: `haex --mcp-agent` with no further argument, standard input closed, at most 60 s. Passed when the output
contains `missing the agent's slug` (printed by `src-tauri/src/mcp_server/helper.rs`). Any other output or a timeout
fails and prints exit code and output.

Android: `am start -W -n space.haex.vault/.MainActivity`; passed when the app's process did not die within 15 s
(a process Android started again after a native crash does not count) and logcat has no `FATAL EXCEPTION` for the
package. The translated arm64 APK may end in the one crash of research R5.

## `linux-install-probe.sh` (from #1462, extended)

```
linux-install-probe.sh <file.deb|file.rpm|file.AppImage>
linux-install-probe.sh --method <id> --channel stable|candidate [--update-from <version>] <install-methods.json>
```

Runs as root inside the method's container image. Download mode: as in #1462 (package manager install, `ldd` must find
every library, start check). Method mode: runs `commands.install` (with the `candidate` replacements for
`--channel candidate`), checks the installed version, the libraries and the start; with `--update-from` it first
installs that version pinned from stable, then runs `commands.update` and checks the version again.

## `windows-install-probe.ps1`

```
windows-install-probe.ps1 <file.exe|file.msi>
```

`.exe`: `Start-Process <file> /S -Wait` (per-user install); `.msi`: `msiexec /i <file> /qn /l*v <log>`. Finds the
installed program through the uninstall entry in the registry, runs the start check, uninstalls (`uninstall.exe /S`,
`msiexec /x … /qn`) and requires the program and the uninstall entry to be gone.

## `macos-install-probe.sh`

```
macos-install-probe.sh --dmg <file.dmg>
macos-install-probe.sh --cask <path to cask file> [--update-from <version>]
```

`--dmg`: `hdiutil attach`, copy `HaexVault.app` to a fresh Applications folder, detach. `--cask`: a local tap
(`brew tap-new`), the cask copied in, `brew install --cask`. Both: report `com.apple.quarantine`, remove it (what "Open
Anyway" does, research R6), start check on `HaexVault.app/Contents/MacOS/haex`; Intel files under Rosetta (`arch -x86_64`),
printed. `--update-from`: install that version's cask first, then `brew upgrade --cask haex-vault`.

## `android-install-probe.sh`

```
android-install-probe.sh <file.apk> [--update-from <previous.apk>]
```

Runs inside the emulator step. Uninstalls the package, installs `--update-from` first if given, then `adb install -r`
the file. With `--update-from` the install must be an update, not a fresh install: `dumpsys package` reports the new
`versionName` and `firstInstallTime` earlier than `lastUpdateTime` (a release APK has no `run-as`, so the probe cannot
look into the app's data). Start check as above, plus the ABI the process runs under
(`getprop ro.product.cpu.abi`, `/proc/<pid>/maps` for `arm64` translation).
