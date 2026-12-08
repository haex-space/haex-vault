//! Conversions between the error type and the errors of other layers: the database, the CRDT engine and plain I/O.

use super::HaexError;
use haex_crdt::db::error::DatabaseError;
use haex_crdt::{Error as CrdtError, MigrationJournal};

impl From<CrdtError> for HaexError {
    /// Maps a `haex-crdt` error into the stable error contract exposed by haex-vault.
    fn from(err: CrdtError) -> Self {
        match err {
            CrdtError::Sqlite(e) => HaexError::CrdtSqlite {
                reason: e.to_string(),
            },
            CrdtError::Io(e) => HaexError::CrdtIo {
                reason: e.to_string(),
            },
            CrdtError::Hlc(reason) => HaexError::CrdtHlc { reason },
            CrdtError::SignatureVerificationFailed {
                first_failed_change,
            } => HaexError::CrdtSignatureVerificationFailed {
                first_failed_change,
            },
            CrdtError::UnexpectedSignatureUnderNoop => HaexError::CrdtUnexpectedSignatureUnderNoop,
            CrdtError::MigrationMissingFromSource { journal, name } => {
                HaexError::MigrationMissingFromSource {
                    journal: journal_label(journal).to_string(),
                    name,
                }
            }
            CrdtError::MigrationContentDrift {
                name,
                expected,
                found,
            } => HaexError::MigrationContentDrift {
                name,
                expected,
                found,
            },
            CrdtError::MigrationCompatibility { reason } => {
                HaexError::MigrationCompatibility { reason }
            }
            CrdtError::CrdtAlreadyInstalled { table } => HaexError::CrdtAlreadyInstalled { table },
            CrdtError::Database(DatabaseError::VaultAlreadyOpenElsewhere { .. }) => {
                HaexError::VaultAlreadyOpenElsewhere
            }
            CrdtError::Database(DatabaseError::TransactionTooLarge { bytes, limit }) => {
                HaexError::TransactionTooLarge { bytes, limit }
            }
            // A `HaexError` returned from inside a `Database::write` / `Database::read`
            // closure travels as `Consumer` and comes back out unchanged.
            CrdtError::Consumer(source) => match source.downcast::<HaexError>() {
                Ok(haex) => *haex,
                Err(source) => HaexError::CrdtInit {
                    reason: source.to_string(),
                },
            },
            // RemoteHlcDriftTooLarge and the remaining database-layer variants have no
            // dedicated haex-vault variant yet; sync (spec 024) adds the ones it surfaces.
            other => HaexError::CrdtInit {
                reason: other.to_string(),
            },
        }
    }
}

impl From<HaexError> for CrdtError {
    /// Carries a haex-vault error out of a `Database::write` / `Database::read` closure; the
    /// reverse mapping above unwraps it again.
    fn from(err: HaexError) -> Self {
        CrdtError::consumer(err)
    }
}

impl From<std::io::Error> for HaexError {
    /// Wraps application-level I/O failures for transport across the Tauri boundary.
    fn from(e: std::io::Error) -> Self {
        HaexError::Io {
            reason: e.to_string(),
        }
    }
}

/// Returns the database table name associated with a migration journal.
pub(super) fn journal_label(j: MigrationJournal) -> &'static str {
    match j {
        MigrationJournal::CrateOwned => "haex_crdt_migrations_no_sync",
        MigrationJournal::ConsumerOwned => "haex_app_migrations_no_sync",
    }
}
