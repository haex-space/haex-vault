# Contract: the install probes

One probe per platform in `scripts/ci/`. Each starts from a clean system, installs one file or runs one method's
commands, starts the program and judges it. Every probe prints, before it judges: the system (name and version), the
file or method, whether it ran under emulation, the install log's tail, and on failure the whole log and what it
observed (the constitution's "tests carry diagnostics" rule). Exit 0 only on success.

## The start check (research R4)

Desktop, two steps. After the first, the app is started without arguments and must still run after 30 s,
with the web view process that draws its window (WebKit on Linux and macOS, WebView2 on Windows).

First: `haex --mcp-agent` with no further argument, standard input closed, at most 60 s. Passed when the output
contains `missing the agent's slug` (printed by `src-tauri/src/mcp_server/helper.rs`). Any other output or a timeout
fails and prints exit code and output.

Android: `am start -W -n space.haex.vault/.MainActivity`; passed when the app's process did not die within 15 s
(a process Android started again after a native crash does not count) and logcat has no `FATAL EXCEPTION` for the
package. The translated arm64 APK may end in the one crash of research R5.

## `linux-install-probe.sh` (from #1462, extended)

```
linux-install-probe.sh <file.deb|file.rpm|file.AppImage>
linux-install-probe.sh --method <id> --channel stable|candidate --version <expected> --commands <folder>
                       [--update-from <version>]
```

Runs as root inside the method's container image. Download mode: as in #1462 (package manager install, `ldd` must find
every library, start check). Method mode: runs `commands.install` (with the `candidate` replacements for
`--channel candidate`), checks the installed version, the libraries and the start. With `--update-from` the machine
first gets that version from stable (the page's commands, then the version by its number when stable already offers a
newer one), is switched to the channel, runs `commands.update` and is checked again.

`<folder>` is written by `scripts/ci/install_commands.py <method> <folder>`, because the containers have no JSON
reader. The commands run unchanged; the package manager's questions are answered through standard input (zypper insists
on a terminal and gets one). For Pacman the probe also checks that the imported key is the one whose fingerprint the
page shows (FR-008).

## `windows-install-probe.ps1`

```
windows-install-probe.ps1 <file.exe|file.msi>
```

`.exe`: `Start-Process <file> /S -Wait` (per-user install); `.msi`: `msiexec /i <file> /qn /l*v <log>`. Finds the
installed program through the uninstall entry in the registry, runs the start check, uninstalls (`uninstall.exe /S`,
`msiexec /x … /qn`) and requires the program and the uninstall entry to be gone.

## `macos-install-probe.sh`

```
macos-install-probe.sh --dmg <file.dmg> [--rosetta]
macos-install-probe.sh --homebrew <folder> --version <expected> [--cask <candidate cask>] [--rosetta]
```

`--dmg`: `hdiutil attach`, copy `HaexVault.app` to a fresh Applications folder, detach. `--homebrew`: the page's
commands (`<folder>` as above) with the tap `haex-space/vault`; `--cask` first replaces the tap's cask by the
candidate's, so the same commands install a release that is not published yet. Then the newest earlier version
in the tap's history is installed (`previous_cask.py`: the tested cask with that version and its checksums, because
Homebrew refuses the syntax of old casks) and the page's update command has to bring the version. Without such a
version the probe fails; that includes 3.2.2, the first release with today's file names. Both modes: report
`com.apple.quarantine`, remove it (what "Open Anyway" does, research R6), start check on
`HaexVault.app/Contents/MacOS/haex`.

Homebrew 6 and later refuse a cask of a foreign tap that is not trusted (https://docs.brew.sh/Tap-Trust), so
the install command names the cask in full: `brew install --cask haex-space/vault/haex-vault` adds the tap and
trusts this one cask. The Intel check uses `brew fetch`, which does not, and runs `brew trust --cask` first.

`--rosetta` runs an Intel file through Rosetta 2 and prints it. Homebrew on Apple Silicon installs no Intel cask, so
with `--homebrew` the probe lets Homebrew fetch the cask's Intel file and check its SHA-256 (`brew fetch --cask
--arch=intel`) and then tests that file like `--dmg`.

The weekly run (`install-tests-weekly.yml`) sets `commands_from_release`: the repository and Homebrew probes
get the commands of the latest release's `install-methods.json`, which the install page shows, for the systems
the branch lists.

## `android-install-probe.sh`

```
android-install-probe.sh <file.apk> [--update-from <previous.apk>]
```

Runs inside the emulator step. Uninstalls the package, installs `--update-from` first if given, then `adb install -r`
the file. With `--update-from` the install must be an update, not a fresh install: `dumpsys package` reports the new
`versionName` and `firstInstallTime` earlier than `lastUpdateTime` (a release APK has no `run-as`, so the probe cannot
look into the app's data). Start check as above, plus the ABI the process runs under
(`getprop ro.product.cpu.abi`, `/proc/<pid>/maps` for `arm64` translation).
