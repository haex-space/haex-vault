//! Whether an unpacked package is laid out as this build expects (spec 122 FR-017).

use std::fs;
use std::io::Read;
use std::path::Path;

use super::InstallError;
use crate::cli_tools::catalog::Layout;

pub(super) fn check(staging: &Path, expected: &Layout) -> Result<(), InstallError> {
    // A layout descriptor is metadata even when the package contains large binaries.
    const MAX_LAYOUT: u64 = 1024 * 1024;
    let found = fs::File::open(staging.join(&expected.file))
        .and_then(|file| {
            let mut bytes = Vec::new();
            file.take(MAX_LAYOUT + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        })
        .ok()
        .filter(|bytes| bytes.len() <= MAX_LAYOUT as usize)
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| value.get(&expected.field)?.as_u64());
    if found == Some(expected.value) {
        Ok(())
    } else {
        Err(InstallError::UnpackRefused {
            reason: "a package layout this version of HaexVault does not know".into(),
        })
    }
}
