//! The diagnostic log as the owner of the kind `diagnostic-log` (spec 112 R5, T031).
//!
//! The sink keeps `haex.log` open and appends to it from its own thread, so the folder is not renamed:
//! the sink is told to empty its own files. Every record queued before is written first, then all go,
//! and the next record starts a new file.

use std::io;
use std::path::PathBuf;

use super::SINK;
use crate::local_data::owner::Owner;

pub struct DiagnosticLogOwner;

impl Owner for DiagnosticLogOwner {
    fn clear_files(&self, _folders: &[PathBuf]) -> Option<io::Result<()>> {
        match SINK.clear() {
            Ok(true) => Some(Ok(())),
            // No log is attached: nothing holds the files, the generic path removes the folder.
            Ok(false) => None,
            Err(error) => Some(Err(error)),
        }
    }
}

#[cfg(test)]
#[path = "clear_tests.rs"]
mod clear_tests;
