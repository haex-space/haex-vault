//! The entries a transfer on this device leaves out because not every system takes their names.

use std::ffi::OsStr;
use std::path::Path;

use super::{measure, Run};
use crate::files::local::edit::check_copied_name;

impl Run<'_, '_> {
    /// Whether `source` may not be written as `name` into `folder`, which is then noted. A folder
    /// that merges into one of that name writes no name.
    pub(super) fn refuses(&mut self, source: &Path, folder: &Path, name: &OsStr) -> bool {
        let is_dir = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
        let target = folder.join(name);
        if target != source && is_dir(source) && is_dir(&target) {
            return false;
        }
        let Err(error) = check_copied_name(&name.to_string_lossy()) else {
            return false;
        };
        self.refused.push(error);
        self.count(measure(source));
        true
    }
}

#[cfg(all(test, unix))]
#[path = "local_names_tests.rs"]
mod tests;
