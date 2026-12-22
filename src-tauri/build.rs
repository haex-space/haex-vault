/// Runs Tauri's compile-time configuration and code generation.
fn main() {
    let windows = tauri_build::WindowsAttributes::new_without_app_manifest();
    if let Err(error) =
        tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
    {
        panic!("{error:#}");
    }
    embed_windows_manifest();
    configure_linux_rpath();
}

/// Embeds the application manifest (Common Controls v6) into every linked target on Windows,
/// test binaries included. Tauri's own manifest reaches only the app binary
/// (`cargo:rustc-link-arg-bins`), so a test binary loaded the system's Common Controls v5, which
/// lacks `TaskDialogIndirect`, and stopped with `STATUS_ENTRYPOINT_NOT_FOUND` before any test ran.
fn embed_windows_manifest() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }
    let manifest_dir =
        std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR for build scripts");
    let manifest = std::path::Path::new(&manifest_dir).join("windows-app-manifest.xml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
}

/// Where a Linux program finds the speech libraries (sherpa-onnx and its ONNX Runtime), which it
/// links as shared libraries (see Cargo.toml). Every Linux build, not only one in the Nix devShell:
/// the release runners build without Nix, and a deb or rpm without this path started into "error
/// while loading shared libraries: libsherpa-onnx-c-api.so" (v3.2.2 on Fedora and Ubuntu).
///
/// - `$ORIGIN`: a build in `target/`, where sherpa-onnx-sys copies the libraries next to the
///   program. The program also runs as haex-vault's MCP helper (`--mcp-agent`), started by Claude
///   Code and Codex without the devShell's environment, so it must not rely on `LD_LIBRARY_PATH`.
/// - `$ORIGIN/../lib/HaexVault`: the deb and the rpm, which install the program as `/usr/bin/haex`
///   and the libraries into the app's own `/usr/lib/HaexVault` (`tauri.linux-x86_64.conf.json`).
///
/// The AppImage gets its own path from linuxdeploy. Nix's linker wrapper records where every Nix
/// library lives, so the devShell needs nothing more.
fn configure_linux_rpath() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN:$ORIGIN/../lib/HaexVault");
}
