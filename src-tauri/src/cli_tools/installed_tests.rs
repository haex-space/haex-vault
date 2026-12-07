//! What a vault has installed, read from the file tree (spec 094, T011, FR-007, FR-013).

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::{
    confirm, older_remains, previous_version, prune_older, resolve, revert, scan, sweep_runs,
    sweep_staging, Found, InstallMarker, InstalledFile, Misfit, Resolution, RevertError,
    CONFIRMED_FILE, MARKER_FILE,
};
use crate::cli_tools::catalog::{Catalog, VendorDefinition};
use crate::cli_tools::platform::PlatformKey;

#[path = "installed_confirmation_tests.rs"]
mod confirmation;
#[path = "installed_incomplete_tests.rs"]
mod incomplete;
#[path = "installed_sweeps_tests.rs"]
mod sweeps;
#[path = "installed_usable_tests.rs"]
mod usable;
#[path = "installed_variants_tests.rs"]
mod variants;

const HOST: Option<PlatformKey> = Some(PlatformKey::LinuxX64);

fn claude() -> VendorDefinition {
    Catalog::shipped().vendor("claude").unwrap().clone()
}

fn codex() -> VendorDefinition {
    Catalog::shipped().vendor("codex").unwrap().clone()
}

/// A complete version folder: marker plus a program of `size` bytes.
fn install(vendor_dir: &Path, vendor: &VendorDefinition, version: &str, size: usize) -> PathBuf {
    install_for(vendor_dir, vendor, version, PlatformKey::LinuxX64, size)
}

fn install_for(
    vendor_dir: &Path,
    vendor: &VendorDefinition,
    version: &str,
    platform: PlatformKey,
    size: usize,
) -> PathBuf {
    let dir = vendor_dir.join(version);
    let executable = dir.join(vendor.executable_for(platform).unwrap());
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::write(&executable, vec![7u8; size]).unwrap();
    InstallMarker::new(
        &vendor.vendor,
        version,
        platform,
        &"a".repeat(64),
        1234,
        size as u64,
        vec![InstalledFile {
            path: vendor.executable_for(platform).unwrap().replace('\\', "/"),
            size: size as u64,
        }],
    )
    .write(&dir)
    .unwrap();
    dir
}

fn usable_versions(found: &[Found]) -> Vec<&str> {
    found
        .iter()
        .filter(|entry| matches!(entry, Found::Usable(_)))
        .map(Found::version)
        .collect()
}

fn confirmed(version_dir: &Path) {
    fs::write(version_dir.join(CONFIRMED_FILE), "").unwrap();
}

fn folders(vendor_dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(vendor_dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

// The variant of a platform (spec 096): what was installed for it fits the host that falls back.

fn abacus() -> VendorDefinition {
    Catalog::shipped().vendor("abacusai").unwrap().clone()
}
