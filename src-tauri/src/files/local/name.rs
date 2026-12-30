//! [`PortableName`]: a name that passed [`check_name`]. Its field is private to this module, so
//! the functions that write a new entry take it instead of a `&str` and no caller can skip the
//! check.

use std::path::Path;

use crate::files::local::edit::{check_stored_name, is_device_name};
use crate::files::{FilesError, FilesErrorCode};

/// A name every system takes. Only [`check_name`] makes one.
#[derive(Debug, Clone, Copy)]
pub struct PortableName<'a>(&'a str);

impl<'a> PortableName<'a> {
    pub fn as_str(self) -> &'a str {
        self.0
    }
}

impl AsRef<Path> for PortableName<'_> {
    fn as_ref(&self) -> &Path {
        Path::new(self.0)
    }
}

/// Whether `name` may name an entry haex-vault writes: the one rule for every system, whichever
/// one runs.
pub fn check_name(name: &str) -> Result<PortableName<'_>, FilesError> {
    check_stored_name(name)?;
    if is_device_name(name) {
        return Err(FilesError::new(
            FilesErrorCode::InvalidName,
            "Windows keeps this name for a device",
        ));
    }
    Ok(PortableName(name))
}
