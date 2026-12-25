//! The version the person chose for a tool in this vault (spec 122 FR-004, FR-016): one line in
//! the vendor's folder, never synced. Without it, or when that version is not installed, the
//! highest complete version is used (spec 094 FR-022).

use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use semver::Version;

use super::catalog::VendorDefinition;
use super::installed::{self, Found};
use super::platform::PlatformKey;
use crate::locks::lock_or_recover;

const FILE: &str = "selected";

pub fn read(vendor_dir: &Path) -> Option<String> {
    let text = fs::read_to_string(vendor_dir.join(FILE)).ok()?;
    Some(text.trim().to_string()).filter(|version| !version.is_empty())
}

/// Held while the choice is written and while older versions are deleted, so that a version that
/// was just chosen is not deleted by a pruning that looked before the choice (FR-016).
pub fn guard() -> MutexGuard<'static, ()> {
    static GUARD: Mutex<()> = Mutex::new(());
    lock_or_recover(&GUARD)
}

/// [`choose`] for a version that is installed; `false` when it is not.
pub fn choose_installed(
    vendor_dir: &Path,
    version: &str,
    vendor: &VendorDefinition,
    host: Option<PlatformKey>,
) -> io::Result<bool> {
    let _guard = guard();
    let installed = installed::scan(vendor_dir, vendor, host).iter().any(
        |entry| matches!(entry, Found::Usable(installation) if installation.version == version),
    );
    if installed {
        choose(vendor_dir, version)?;
    }
    Ok(installed)
}

/// Makes `version` the one in use: the choice is written only while a higher version lies next to
/// it, otherwise the rule without a choice already names it.
pub fn choose(vendor_dir: &Path, version: &str) -> io::Result<()> {
    let chosen = Version::parse(version).ok();
    let higher = fs::read_dir(vendor_dir)?
        .flatten()
        .filter_map(|entry| Version::parse(entry.file_name().to_str()?).ok())
        .any(|other| chosen.as_ref().is_some_and(|chosen| other > *chosen));
    if higher {
        write(vendor_dir, version)
    } else {
        clear(vendor_dir)
    }
}

fn write(vendor_dir: &Path, version: &str) -> io::Result<()> {
    fs::write(vendor_dir.join(FILE), version)
}

pub fn clear(vendor_dir: &Path) -> io::Result<()> {
    match fs::remove_file(vendor_dir.join(FILE)) {
        // Nothing to clear is the common case.
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;
