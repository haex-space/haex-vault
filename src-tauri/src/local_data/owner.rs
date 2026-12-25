//! What the owner of a kind says about its deletion (spec 112 R5, T030). A kind without an owner uses
//! the defaults: it is never busy, nothing runs before or after, and its folders are removed by the
//! generic path of [`super::clear`]. Kinds that still need an unload or download-coordination owner are
//! refused until that owner is connected.

use std::io;
use std::path::PathBuf;

use haex_crdt::rusqlite::{self, Connection};

use crate::error::Result;

/// The owner of one kind.
pub trait Owner: Send + Sync {
    /// Tables the registry does not give this kind whose rows go with it, in the same transaction.
    fn extra_tables(&self, _conn: &Connection) -> rusqlite::Result<Vec<String>> {
        Ok(Vec::new())
    }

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

    /// Whether `before` cleared this kind's tables as part of the owner's operation. When true, the
    /// generic delete is skipped so a new registration cannot be erased after the owner returns.
    fn clears_tables(&self) -> bool {
        false
    }
}

struct DeferredOwner(&'static str);

impl Owner for DeferredOwner {
    fn busy(&self) -> Option<String> {
        Some(self.0.to_owned())
    }
}

static DEV_EXTENSIONS_OWNER: DeferredOwner = DeferredOwner(
    "clearing development extensions is unavailable until their unload owner is connected",
);
static MODELS_OWNER: DeferredOwner = DeferredOwner(
    "clearing models is unavailable until downloads and active model use are coordinated",
);

/// The owner of the kind `id`, `None` for a kind that needs none.
pub fn owner_of(id: &str) -> Option<&'static dyn Owner> {
    match id {
        "diagnostic-log" => Some(&crate::diagnostic_log::clear::DiagnosticLogOwner),
        "dev-extensions" => Some(&DEV_EXTENSIONS_OWNER),
        "models" => Some(&MODELS_OWNER),
        crate::selftest::KIND => Some(&crate::selftest::owner::SelfTestOwner),
        _ => None,
    }
}
