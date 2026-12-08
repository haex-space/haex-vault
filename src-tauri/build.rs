/// Runs Tauri's compile-time configuration and code generation.
fn main() {
    let windows = tauri_build::WindowsAttributes::new_without_app_manifest();
    if let Err(error) =
        tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
    {
        panic!("{error:#}");
    }
    embed_windows_manifest();
    configure_nix_devshell_linker();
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
    let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("windows-app-manifest.xml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
}

/// Linker settings for a build in haex-vault's Nix devShell, where every library comes from Nix
/// (atoms `haex-vault` 0.15.0): Nix's linker wrapper already records where each one lives, so
/// only the program's own folder remains. Native builds and non-Linux targets keep their
/// toolchain defaults.
fn configure_nix_devshell_linker() {
    let is_linux = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux");
    if !is_linux || !is_nix_toolchain() {
        return;
    }
    // The program also runs as haex-vault's MCP helper (`--mcp-agent`), started by Claude Code and
    // Codex without the devShell's environment. The speech libraries that the build copies next to
    // the program must be found from the program's own folder, or the helper dies at start and the
    // delegate reports "Connection closed" for haex-vault's tools.
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
}

/// `RUSTC` is set by Cargo for build scripts, but isn't guaranteed to be an
/// absolute path (observed here as the bare string `"rustc"`, resolved via
/// `PATH` rather than passed through already-resolved) — so resolve it
/// ourselves and check the result, rather than the raw env var.
fn is_nix_toolchain() -> bool {
    let Ok(rustc) = std::env::var("RUSTC") else {
        return false;
    };
    let rustc_path = std::path::Path::new(&rustc);
    if rustc_path.is_absolute() {
        return rustc_path.starts_with("/nix/store/");
    }
    let Ok(path_var) = std::env::var("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(&rustc))
        .find(|candidate| candidate.is_file())
        .is_some_and(|resolved| resolved.starts_with("/nix/store/"))
}
