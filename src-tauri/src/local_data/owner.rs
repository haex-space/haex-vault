//! What the owner of a kind says about its deletion (spec 112 R5, T030). A kind without an owner uses
//! the defaults: it is never busy, nothing runs before or after, and its folders are removed by the
//! generic path of [`super::clear`]. An owner exists when something holds the files open or has to be
//! told first: the diagnostic log's writer keeps its file open, a download keeps the models busy.

use std::io;
use std::path::PathBuf;

use crate::error::Result;

/// The owner of one kind.
pub trait Owner: Send + Sync {
    /// Why the kind cannot be deleted now (a download is running), `None` when it can. It never waits.
    fn busy(&self) -> Option<String> {
        None
    }

    /// Runs before anything is deleted (unload what uses the data). An error stops the deletion with
    /// nothing changed.
    fn before(&self) -> Result<()> {
        Ok(())
    }

    /// Runs after the deletion, also after a partial one.
    fn after(&self) {}

    /// Clears the kind's folders itself, when a writer holds them open and a rename would fail or lose
    /// lines. `None` leaves the folders to the generic path. `Some(Err(..))` means the owner could not
    /// clear them; nothing is renamed then.
    fn clear_files(&self, _folders: &[PathBuf]) -> Option<io::Result<()>> {
        None
    }
}

/// The owner of the kind `id`, `None` for a kind that needs none.
pub fn owner_of(id: &str) -> Option<&'static dyn Owner> {
    match id {
        "diagnostic-log" => Some(&crate::diagnostic_log::clear::DiagnosticLogOwner),
        _ => None,
    }
}
