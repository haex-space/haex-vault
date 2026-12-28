//! Whether an unpacked package is laid out as this build expects (spec 122 FR-017).

use std::fs;
use std::path::Path;

use super::InstallError;
use crate::cli_tools::catalog::Layout;

pub(super) fn check(staging: &Path, expected: &Layout) -> Result<(), InstallError> {
    let found = fs::read(staging.join(&expected.file))
        .ok()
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
