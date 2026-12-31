<p align="center"><img src="src-tauri/icons/source/haex-vault-icon.png" alt="HaexVault app icon" width="112"></p>

<h1 align="center">HaexVault</h1>

<p align="center"><strong>Sync files and app data across your devices.</strong></p>

<p align="center">HaexVault syncs files and data directly between your devices. No central sync server is required: devices on the same local network can sync without an internet connection.</p>

<p align="center"><a href="https://github.com/haex-space/haex-vault/releases/latest">Download HaexVault</a> · <a href="#how-sync-works">How sync works</a> · <a href="#build-from-source">Build from source</a></p>

## Keep your devices and data together

Your vault stays usable on each device, even when the network is down. Linked
devices exchange changes when they can reach each other: directly over the
local network at home, or over the internet when you are away.

Devices exchange vault changes over an authenticated, encrypted QUIC
connection. No server is required to store or sync your vault. Depending on
the network, relay services can help devices find or reach one another; on
the same LAN, they can sync without internet access.

## What this lets you do

- **Browse your phone from your desktop.** Open files on another reachable device from HaexVault.
- **Back up phone data to a device you control.** Set up file sync from your Android phone to your desktop or an encrypted folder you choose. Android contacts can also sync with the vault and appear on your other devices.
- **Keep using your vault offline.** Read and change local data without a network connection. Changes sync when your devices can connect again.
- **Use one vault across your devices.** Passwords, contacts and other vault data follow the vault's sync rules; files can be browsed or copied through configured file sync.

## See HaexVault

Screenshots show HaexVault on desktop with sample data in a fresh demo vault.

<p align="center">
  <img src="docs/images/readme/01-start-dark.png" alt="The HaexVault start screen in dark mode with options to create a vault, link a device or open a file" width="48%">
  <img src="docs/images/readme/02-app-launcher.png" alt="Opening apps from the HaexVault app launcher" width="48%">
</p>
<p align="center"><sub>Create, link or open a vault · Open the tools and apps in your vault</sub></p>

<p align="center">
  <img src="docs/images/readme/03-files.png" alt="Browsing files from the HaexVault workspace" width="48%">
  <img src="docs/images/readme/04-passwords.png" alt="Organizing password entries in HaexVault" width="48%">
</p>
<p align="center"><sub>Browse files on a device · Keep credentials organized in your vault</sub></p>

<p align="center">
  <img src="docs/images/readme/05-contacts.png" alt="Managing contacts in HaexVault" width="48%">
  <img src="docs/images/readme/06-settings.png" alt="HaexVault settings for language, device name and session restore" width="48%">
</p>
<p align="center"><sub>Keep contacts in the vault · Set up HaexVault and choose how each device behaves</sub></p>

## How sync works

Each device keeps its own encrypted copy of the vault. When two linked devices
can reach one another, they exchange changes over an authenticated QUIC
connection. The sync does not depend on a server holding the vault or carrying
its data.

- **At home:** devices on the same local network can sync directly, even when
  the internet is unavailable.
- **Away from home:** a desktop can browse or receive backups from a phone when
  both devices are reachable over the internet. Network configuration and
  firewalls can affect reachability.
- **While disconnected:** each device remains usable with its local data and
  syncs changes after connectivity returns.

### How two devices connect

Two linked devices find each other through a Nostr relay, which only carries
short, encrypted announcements and never vault data. Then they connect
directly or through an iroh relay, which only forwards encrypted traffic.
The three pictures follow one connection step by step.

**Same network.** The devices find each other and connect directly.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/connect/flow-same-dark.svg">
    <img src="docs/images/readme/connect/flow-same-light.svg" alt="Two devices on the same network find each other through a Nostr relay and connect directly. Four numbered steps." width="100%">
  </picture>
</p>

**Different networks.** The connection starts through the iroh relay and moves onto a direct path once one opens.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/connect/flow-networks-dark.svg">
    <img src="docs/images/readme/connect/flow-networks-light.svg" alt="Two devices on different networks find each other through a Nostr relay, start through an iroh relay and move onto a direct path. Five numbered steps." width="100%">
  </picture>
</p>

**Direct path blocked.** When no direct path opens, for example behind a strict firewall, the connection stays on the relay.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/connect/flow-blocked-dark.svg">
    <img src="docs/images/readme/connect/flow-blocked-light.svg" alt="Two devices find each other through a Nostr relay, but the direct path is blocked, so the connection stays on the iroh relay. Five numbered steps." width="100%">
  </picture>
</p>

The same walkthrough, with controls to play and step through it, is on the
[haex.space sync page](https://haex.space/docs/architecture/sync).

On Android, sync runs while HaexVault is in the foreground. When you open the
app again, it catches up on changes made elsewhere.

## Extend HaexVault with web apps

Build an app with Vue, React, Angular, Svelte or another SPA framework. Apps
can store structured data in SQLite; HaexVault's CRDT-based sync replicates
changes and resolves concurrent edits across devices, so developers do not
have to implement sync themselves.
With the required permissions, apps can use files, internet access, contacts,
AI agents and other HaexVault capabilities. Users grant those permissions.

## AI assistant

HaexVault includes an assistant that can use tools you allow. Run a supported
model locally, or configure an AI provider. Local inference can work without
sending prompts to an external model service; provider-backed models require
that provider to be reachable.

## Get started

Download an installer or APK from the [latest GitHub release](https://github.com/haex-space/haex-vault/releases/latest). HaexVault currently targets Linux, macOS, Windows and Android. On first launch, create a vault or link this device to one you already use.

Every file of a release has a build provenance attestation. With the [GitHub CLI](https://cli.github.com/), `gh attestation verify <file> --repo haex-space/haex-vault` checks that the release workflow of this repository built the file from the tagged commit.

The project is under active development. Installer availability and feature coverage can change between releases; check the release notes for the current build.

## Build from source

HaexVault is a Tauri 2 app with a Nuxt frontend and a Rust backend. The build
instructions, platform prerequisites, Android setup and release process are
in the [developer and maintainer guide](#building-haexvault).

## Project documentation

- [Development guide](#building-haexvault) — build, test and release HaexVault.
- [Specifications](specs/) — detailed product behavior and technical contracts.
- [License](#license) — AGPL-3.0-or-later.

<details>
<summary>Developer and maintainer guide</summary>

## Building HaexVault

HaexVault is a Tauri 2 app with a Nuxt frontend and a Rust backend. CI builds
and tests it on Ubuntu 24.04 (`.github/workflows/ci.yml`); Windows and macOS
are built by `platform-probes.yml`, `llamacpp-platforms.yml` and
`desktop-release.yml`. The requirements of the systems below follow those of
Tauri and HaexVault's native dependencies.

### Requirements on every system

- **Rust** 1.95 or newer through [rustup](https://rustup.rs) (`rust-version`
  in `src-tauri/Cargo.toml`; CI pins 1.98.1).
- **Node.js** `^22.19.0`, `^24.11.0` or `>=26` and **pnpm** 9.15 through
  Corepack: `corepack enable`.
- Native build tools for these crates, all compiled from source during the
  Rust build:
  - SQLCipher with a vendored OpenSSL (`rusqlite` from `haex-crdt`) needs a C
    compiler, **Perl**, **make** and **libclang** (its bindings are generated
    with bindgen).
  - `aws-lc-sys` (rustls) needs a C/C++ compiler.
  - llama.cpp, the local inference engine (`llama-cpp-sys-2`), needs **CMake**
    and a C++ compiler.

### Linux

**Debian / Ubuntu** (what CI installs):

```bash
sudo apt install libwebkit2gtk-4.1-dev build-essential cmake curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev \
  libasound2-dev libclang-dev libpipewire-0.3-dev libxkbcommon-dev
```

**Arch**:

```bash
sudo pacman -S --needed webkit2gtk-4.1 base-devel cmake curl wget file openssl \
  appmenu-gtk-module libappindicator-gtk3 librsvg xdotool alsa-lib pipewire libxkbcommon clang perl
```

**Fedora**:

```bash
sudo dnf install webkit2gtk4.1-devel openssl-devel cmake curl wget file \
  libappindicator-gtk3-devel librsvg2-devel libxdo-devel alsa-lib-devel pipewire-devel libxkbcommon-devel \
  clang-devel perl-FindBin perl-IPC-Cmd
sudo dnf group install "c-development"
```

`libasound`/`alsa-lib` is for microphone input (the default `voice` feature).
`libpipewire` and `libxkbcommon` are for seeing the screen (the default `desktop-control` feature).

The repository's Nix devShell supplies everything instead, WebKitGTK and the
GTK stack included: the compiler, Java, Android SDK/NDK and the CUDA build
environment. The packages above are not needed with it. `pnpm tauri:dev` and
`pnpm test:e2e` run the app with Nix's Mesa as its GL stack
(`scripts/with-nix-gl.sh`, the devShell's `haex-nix-gl`); only the NVIDIA
CUDA driver comes from the host, because it has to match the loaded kernel
module.

```bash
nix develop --command pnpm install --frozen-lockfile
nix develop --command pnpm tauri:dev:cuda
```

Alternatively, enter `nix develop` once and run `pnpm tauri:dev:cuda` inside
it. `direnv` with the repository's `.envrc` provides the same project environment.
For a CPU build use `pnpm tauri:dev` inside that environment.

Global Android compiler exports (`CC`, `CXX`, `AR`, and related tools) and
personal CUDA library-path workarounds are unnecessary. Remove them from the
shell startup configuration. Existing terminals retain old values; clear those
values before entering the project shell, or start a fresh login session.
The project's Android commands also obtain their SDK/NDK and Java from the
devShell. Building with a separately installed host toolchain remains supported
outside the devShell.

When switching an existing build directory from the host toolchain to Nix,
clear llama.cpp's cached compiler paths once:

```bash
nix develop --command cargo clean \
  --manifest-path src-tauri/Cargo.toml -p llama-cpp-sys-2
```

### macOS

- Xcode, or the Xcode Command Line Tools: `xcode-select --install`. They
  bring the C compiler, make and Perl.
- CMake: `brew install cmake`.
- The app runs on macOS 10.15 or newer (`minimumSystemVersion` in
  `src-tauri/tauri.conf.json`): llama.cpp uses `std::filesystem`.
- If bindgen cannot find libclang: `brew install llvm`, then set
  `LIBCLANG_PATH` to its `lib` directory (`$(brew --prefix llvm)/lib`).

### Windows

- [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
  with the "Desktop development with C++" workload (it includes CMake), and
  the MSVC Rust toolchain (rustup's default on Windows).
- WebView2 Runtime: part of Windows 10 (1803+) and 11. Otherwise install the
  Evergreen Bootstrapper.
- LLVM for libclang: `winget install LLVM.LLVM`, then set `LIBCLANG_PATH` to
  its `bin` directory (for example `C:\Program Files\LLVM\bin`).
- [Strawberry Perl](https://strawberryperl.com/) for the OpenSSL build.
  [NASM](https://www.nasm.us/) is optional; without it OpenSSL builds without
  assembly routines.

### Build and run

```bash
pnpm install
pnpm tauri:dev      # development build with hot reload
pnpm tauri:build    # release bundle
```

On Windows run `pnpm tauri dev` instead. `tauri:dev` goes through a Bash
wrapper (`scripts/with-nix-gl.sh`) that only matters inside the Linux Nix
devShell.

The first Rust build compiles llama.cpp and takes several minutes. NVIDIA GPUs: `pnpm tauri:dev:cuda`. On a
Mac llama.cpp uses the GPU (Metal) without a flag. See
[Local inference build](#local-inference-build).

### End-to-end tests

The end-to-end suite runs on Linux only. It drives the app through
`tauri-driver` and WebKit's WebDriver on a virtual screen. Other platforms
are planned in [scripts/e2e/PLATFORMS.md](scripts/e2e/PLATFORMS.md).

```bash
sudo apt install webkit2gtk-driver xvfb    # Debian / Ubuntu
cargo install tauri-driver --locked --version 2.0.6
pnpm test:e2e
```

`WebKitWebDriver` must be the same version as the WebKitGTK the app uses. The
suite checks this before it starts; in the Nix devShell both come from the same
package.

The same suite also runs against the Android app in an emulator; see
[scripts/e2e/PLATFORMS.md](scripts/e2e/PLATFORMS.md).

### Android

HaexVault runs as an Android app from Android 8 (API 26) on
([spec 043](specs/043-android-build/spec.md)). The Nix devShell brings the
Android SDK, the NDK, Java 17 and a Rust toolchain with the Android targets;
it sets `ANDROID_HOME`, `NDK_HOME`, `ANDROID_NDK_ROOT` and `JAVA_HOME`.

```bash
nix develop --command pnpm tauri android build --debug --apk --split-per-abi --target aarch64 --target x86_64
adb install -r src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk     # phone
adb install -r src-tauri/gen/android/app/build/outputs/apk/x86_64/debug/app-x86_64-debug.apk   # emulator
```

Without building: every pull request's CI run has the debug APKs as the
artifact `haex-android-debug-ci`. They are signed with the CI's debug key, so
uninstall a locally built HaexVault before installing one of them (and the other
way round); uninstalling deletes the vaults on the phone.

Development mode with hot reload: `nix develop --command pnpm tauri android dev`
for an emulator, add `--host` for a phone in the same network.

#### Release key

Release APKs are signed with HaexVault's own key. Every update must be signed
with the same key: if it is lost, installed apps can no longer be updated,
only uninstalled (which deletes their vaults). The key is never in the
repository. The person who maintains HaexVault creates it once and keeps the
keystore and its password safe outside GitHub:

```bash
keytool -genkeypair -keystore haexvault-release.keystore -storetype PKCS12 \
  -alias haex-vault -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=HaexVault"
keytool -list -v -keystore haexvault-release.keystore -alias haex-vault   # SHA256 fingerprint
```

A PKCS12 keystore has one password for the store and the key. The workflow
`.github/workflows/android-release.yml` reads it from these repository
settings (Settings → Secrets and variables → Actions):

| Name                   | Kind     | Content                                                                |
| ---------------------- | -------- | ---------------------------------------------------------------------- |
| `ANDROID_KEY_BASE64`   | secret   | the keystore, `base64 -w0 haexvault-release.keystore`                  |
| `ANDROID_KEY_ALIAS`    | secret   | the key alias (`haex-vault` above)                                     |
| `ANDROID_KEY_PASSWORD` | secret   | the keystore password                                                  |
| `ANDROID_CERT_SHA256`  | variable | the certificate's SHA-256 fingerprint (public), as `keytool` prints it |

A release (see "Releasing" below) builds the APKs unsigned, signs them in a
separate job that runs no code of the project, and checks their certificate
against `ANDROID_CERT_SHA256`. Raise the version for every
release: Android installs an APK over the previous one only with a higher
version code, which Tauri derives from the version. Starting
`android-release.yml` by hand builds and checks the APKs without a release
(artifact `haex-android-release`). Without the secrets the workflow fails; it
never publishes an unsigned APK.

To sign a release build locally, put a `keystore.properties` (ignored by
git) next to `src-tauri/gen/android/build.gradle.kts`:

```properties
storeFile=/absolute/path/to/haexvault-release.keystore
keyAlias=haex-vault
password=...
```

### Releasing

A release is a tag `v<version>` on a commit of `main`:

1. Raise `version` in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`
   in a pull request and merge it.
2. Tag the merge commit and push the tag: `git tag v<version> <commit>` and
   `git push origin v<version>`.

The tag starts `.github/workflows/release.yml`. It first checks that the tag
is on `main` and equals the version, then runs, side by side, the whole CI
(including the Android end-to-end suite and the Windows and macOS platform
probes, which branch protection leaves optional), the desktop installers, the
signed APKs, the llama.cpp engine with a real model on Windows and macOS
(`llamacpp-platforms.yml`) and the tests the CI skips because they need a real
model (`model-suites.yml`). Every installer and APK is installed and started on
a clean system, except that no emulator starts the arm64 APK completely: start
that one on a phone before you tag.

Only when every job passed does the release go out, in this order:

1. It attests the build provenance of every file and creates the GitHub release
   with all files and `SHA256SUMS.txt`, marked **Pre-release**. No install method
   serves a prerelease.
2. It installs, starts and updates HaexVault from the package repositories'
   candidate channel and with a Homebrew cask made for the prerelease.
3. It makes the release the **latest** one. The package repositories, the
   Homebrew tap and the website take it over from there.
4. It waits until the repositories and the tap serve the version and installs
   from them with the commands of the install page.

What to do when a job fails:

- **Up to step 2** users still get the previous release. If GitHub had no runner
  or a test is flaky, use "Re-run failed jobs". If something is broken, fix it
  and release a new version; do not reuse the tag, because the repositories do
  not fetch the same tag twice.
- **In step 3** use "Re-run failed jobs".
- **In step 4** the release is already out: release a fix. Until it is ready,
  `gh release edit v<version> --prerelease` makes the website and Homebrew offer
  the previous release again. It does not help with APT, DNF and Zypper: their
  repositories keep every version and offer the highest one.

Do not use "Re-run all jobs" once the prerelease exists. It would replace files
that were already tested, so the run refuses it.

The release needs the repository secret `HOMEBREW_TAP_DISPATCH_TOKEN` to start
the tap's cask sync: a fine-grained access token for `haex-space/homebrew-vault`
only, with the permission "Actions: Read and write". The run fails before any
build when it is missing or expired.

### Desktop releases

`.github/workflows/desktop-release.yml` builds the installers for Linux
(`.deb`, `.rpm`, `.AppImage`), Windows (`.exe` installer and `.msi`) and macOS
(`.dmg` for Apple Silicon and for Intel), each with local inference and voice;
the release workflow attaches them to the release. Starting the workflow by
hand, or a pull request that changes it, builds the installers without a
release (artifacts `haex-desktop-<platform>`).

The installers are not signed yet, so Windows SmartScreen and macOS Gatekeeper
warn when they are opened. macOS signing and notarization start on their own
once these repository secrets exist (they need a paid Apple Developer
account):

| Secret                       | Content                                                    |
| ---------------------------- | ---------------------------------------------------------- |
| `APPLE_CERTIFICATE`          | the "Developer ID Application" certificate, `.p12`, base64 |
| `APPLE_CERTIFICATE_PASSWORD` | the password of that `.p12`                                |
| `APPLE_SIGNING_IDENTITY`     | the certificate's name, `Developer ID Application: …`      |
| `APPLE_ID`                   | the Apple ID used for notarization                         |
| `APPLE_PASSWORD`             | an app-specific password of that Apple ID                  |
| `APPLE_TEAM_ID`              | the team ID                                                |

With a signed build, `bundle.macOS.entitlements` also has to grant
`com.apple.security.device.audio-input`, or the hardened runtime blocks the
microphone. Windows signing is not wired up.

## Running a marketplace

HaexVault can load extensions from multiple marketplaces. To run one for a
team or for self-hosting, implement the protocol in
[the marketplace API specification](specs/069-marketplace/contracts/marketplace-api.md):
`GET /health`, `/extensions`, `/extensions/{slug}`,
`/extensions/{slug}/download` and `/categories`, including each version's
SHA-256 digest and size. Add the marketplace under Settings → Extensions →
Marketplaces. Optional Bearer or Basic credentials are stored in the password
manager and sent only over `https`.

## Development setup

The repository uses the Claude speckit integration. After a fresh clone,
restore the ignored local `/speckit.*` entrypoints with:

```bash
specify init --here --ai claude --offline
```

Install the repository's pre-commit checks with `pnpm setup:git-hooks`. The
hook checks staged source files before each commit when Python 3 is available;
otherwise it prints a warning and skips. CI checks the full tree.

### Local inference build

In the Linux Nix devShell every library comes from Nix, WebKitGTK 4.1
included; `nix develop --command cargo …` needs no wrapper.

HaexVault uses **llama.cpp** (`llama-cpp-2` 0.1.160) as its only local LLM
engine, behind the default `llm-llamacpp` feature (spec 070,
[ADR-0023](docs/adr/0023-second-local-inference-engine.md)). It loads the
supported GGUF models in the catalog, including Qwen3, Qwen3.5 and Gemma 4.
Processors that lack the compiled x86 extensions are rejected before loading;
there is no fallback engine. Local LLM builds are supported on desktop and
Android. iOS is not a supported build target.

The first build compiles llama.cpp through CMake and takes several minutes.
`cargo build --no-default-features` skips local inference and voice control.

For an NVIDIA GPU:

```bash
pnpm tauri:dev:cuda      # tauri dev with --features llm-llamacpp-cuda
# or
CUDAARCHS=86 cargo build --features llm-llamacpp-cuda
```

The CUDA build links cudart and cuBLAS statically, so the app needs only the
driver at run time. It needs `nvcc` (CUDA toolkit ≥ 12) and the static
libraries in `$CUDA_LIBRARY_PATH/lib64`; the Nix devShell sets that variable.
`CUDAARCHS` limits the kernels to your card (`native` in the `pnpm` scripts,
`86` for an RTX 30xx/A2000); without it ggml compiles every architecture. On a
Mac, llama.cpp uses Metal on its own.

With the distro `nvcc` of Ubuntu/Pop!_OS (12.0) the final link can fail with
`relocation R_X86_64_PC32 cannot be used against symbol 'stderr'; recompile with
-fPIC`. Build with `CUDAFLAGS=-Xcompiler=-fPIC`. CMake reads `CUDAFLAGS` and
`CUDAARCHS` only on the first configure, so run `cargo clean -p llama-cpp-sys-2`
after changing them. If the machine runs out of memory, set
`CMAKE_BUILD_PARALLEL_LEVEL=2`: CMake otherwise starts `nvcc` fully parallel,
whatever cargo's `-j` says.

The Android build cross-compiles llama.cpp with the NDK; set `ANDROID_NDK` to
the NDK (the devShell does), or the build script takes the newest one it finds.

### Running the local-inference integration test

The real-runtime tests are skipped by default because they need a GGUF file on
disk. To exercise them, point `HAEX_TEST_GGUF` at any supported GGUF and add
`--ignored`:

```bash
HAEX_TEST_GGUF=~/path/to/model.gguf \
  cargo test --manifest-path src-tauri/Cargo.toml \
  --test llamacpp_inference measures_the_speed -- --ignored --nocapture
```

`HAEX_LLAMACPP_GPU_LAYERS` and `HAEX_LLAMACPP_THREADS` can override the
engine's placement and thread count. The catalog supplies the model's template
and tokenizer metadata; llama.cpp reads the tokenizer from the GGUF.

### Local model presets

Qwen3.5-4B Q4_K_M is the desktop preset, Qwen3-1.7B Q4_K_M is the smartphone
preset, and Qwen3-0.6B Q4_K_M is the low-memory fallback. See
[ADR-0002](docs/adr/0002-local-model-profiles.md) for the platform boundary and
rationale.

### Running the real local CLI tool-loop test

The tool-loop suite contains one hardware/model-dependent acceptance test.
It loads the GGUF, verifies that the model requests `run_command`, approves
only the exact harmless fixture command, executes it through HaexVault's real CLI
tool, and verifies that the output is included in the final model response:

```bash
HAEX_TEST_GGUF=~/path/to/tool-capable-model.gguf \
  cargo test --manifest-path src-tauri/Cargo.toml \
  --test chat_tool_loop_permissions \
  a_real_local_model_can_request_and_process_a_cli_command \
  -- --ignored --nocapture
```

The model must support tool calling. The test is ignored by default so normal
developer test runs stay fast. CI runs the deterministic
`ci_e2e_loaded_model_can_request_and_process_a_cli_command` test in the
`Rust checks` jobs; this keeps the CI gate independent of model
sampling and network-hosted weights. For CUDA with the default llama.cpp
engine, add `--features llm-llamacpp-cuda` before `--test`.

## License

HaexVault is free software under the GNU Affero General Public License, version 3 or
any later version (AGPL-3.0-or-later). The full text is in [LICENSE](LICENSE).

</details>
