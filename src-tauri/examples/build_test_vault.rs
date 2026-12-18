//! Builds the published test vault of the self-test (spec 111 T016, research R3, ADR 0031).
//!
//! ```text
//! cargo run --manifest-path src-tauri/Cargo.toml --no-default-features \
//!   --example build_test_vault -- <output-dir>
//! ```
//!
//! The output directory gets `haex-selftest.db` and `passphrase.txt`, the passphrase generated for
//! this build. Both belong together in one workflow artifact; neither is committed. Stdout carries
//! the two fingerprints (`identity=` and `content=`) and the paths, never the passphrase.

use std::fs;
use std::path::PathBuf;

use haex_lib::selftest::vault_builder::{build, fresh_passphrase};

const PASSPHRASE_FILE: &str = "passphrase.txt";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "test-vault".into()),
    );
    fs::create_dir_all(&out)?;
    let passphrase = fresh_passphrase();
    let built = build(&out, &passphrase)?;
    let file = out.join(PASSPHRASE_FILE);
    fs::write(&file, format!("{passphrase}\n"))?;
    restrict(&file)?;
    println!("identity={}", built.identity);
    println!("content={}", built.content);
    println!("vault={}", built.path.display());
    println!("passphrase-file={}", file.display());
    Ok(())
}

/// The passphrase file is readable by its owner only.
#[cfg(unix)]
fn restrict(file: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(file, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn restrict(_file: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}
