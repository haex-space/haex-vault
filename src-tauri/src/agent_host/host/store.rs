//! The transcript store of the host (data-model.md, research R5): one SQLite file, one transaction
//! per effect. Everything that must be true together is written through [`Store::transaction`]:
//! giving the next sequence number and appending the event or result with its outbox rows; recording
//! a nonce and applying the command; advancing the time high-water mark and pruning nonces.
//!
//! The store is synchronous. Callers on an async runtime run it on a blocking thread (T015).

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use haex_crdt::rusqlite::{Connection, ErrorCode, TransactionBehavior};
use serde_json::Value;

use super::store_schema::{SCHEMA_VERSION, TABLES};
mod outbox;
use crate::agent_host::protocol::seal::PeerKey;

mod private_file;
mod tx;

use private_file::prepare_private_store_path;
pub use tx::Tx;
use tx::{meta, set_meta};

/// How long a retained result, and a read-only entry of the command log, is kept (the validity of
/// a result, contracts/protocol.md).
/// The folder under `<AppLocalData>` that holds the store, `host.db` (research R5). It belongs to
/// the device, not to a vault, and is registered as protected device-local data (spec 112): deleting
/// it forgets the nonces, which would let a command that is still valid be replayed.
pub const FOLDER: &str = "agent-host";

const RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// The commands that only read. Their log entries and the bodies of their results are small and
/// are kept for [`RETENTION_MS`]; a result page is fetched again, not stored (data-model.md).
const READ_ONLY_COMMANDS: [&str; 4] = ["list", "resultHistory", "history", "output"];

const META_SCHEMA_VERSION: &str = "schema_version";
const META_TIME_HIGH_WATER: &str = "time_high_water_ms";
const META_SKEW_TOLERANCE: &str = "skew_tolerance_ms";
const META_PROBE: &str = "probe_at_ms";

/// Builds the sealed message of an event with the given number for one recipient; the text of the
/// error is why it could not.
pub type EventSealer<'a> = dyn FnMut(u64, &PeerKey) -> Result<Vec<u8>, String> + 'a;

/// Builds the sealed message of a result with the given number.
pub type ResultSealer<'a> = dyn FnMut(u64) -> Result<Vec<u8>, String> + 'a;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the transcript store failed: {0}")]
    Sqlite(#[from] haex_crdt::rusqlite::Error),
    #[error("could not prepare the folder of the transcript store: {0}")]
    Io(#[from] std::io::Error),
    #[error("a stored body is not JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the store has schema version {found}, this build reads {SCHEMA_VERSION}")]
    SchemaVersion { found: i64 },
    #[error("the store was created with a skew tolerance of {stored} ms, not {requested} ms")]
    SkewTolerance { stored: i64, requested: i64 },
    #[error("the store holds a value that does not fit: {0}")]
    Corrupt(&'static str),
    #[error("the transcript store is closed")]
    Closed,
    #[error("a message could not be sealed: {0}")]
    Seal(String),
}

impl StoreError {
    /// Whether the store cannot be written now: SQLite reports it full, read-only, busy or locked,
    /// or an I/O error (FR-018). What failed so is held until a probe succeeds (data-model.md).
    pub fn is_unavailable(&self) -> bool {
        match self {
            Self::Io(_) => true,
            Self::Sqlite(error) => matches!(
                error.sqlite_error_code(),
                Some(
                    ErrorCode::DiskFull
                        | ErrorCode::ReadOnly
                        | ErrorCode::SystemIoFailure
                        | ErrorCode::DatabaseBusy
                        | ErrorCode::DatabaseLocked
                        | ErrorCode::CannotOpen
                )
            ),
            _ => false,
        }
    }
}

/// An event as stored: the body is the JSON the controller receives.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredEvent {
    pub seq: u64,
    pub kind: String,
    pub body: Value,
    pub created_at: i64,
}

/// A result as retained for a recipient (data-model.md `results`).
#[derive(Debug, Clone, PartialEq)]
pub struct StoredResult {
    pub seq: u64,
    pub command_type: String,
    pub body: Value,
    pub created_at: i64,
}

/// A sealed message still to be handed to the relay for one controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxRow {
    /// Empty for a result on the control stream.
    pub session_id: String,
    pub seq: u64,
    pub recipient: PeerKey,
    pub sealed: Vec<u8>,
    /// When the sealed envelope expires; the outbox does not publish it after that.
    pub expires_at: i64,
    pub attempts: u32,
    pub next_try_at: i64,
}

/// One entry of the command log (FR-010).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRow {
    pub id: i64,
    pub at: i64,
    pub sender: PeerKey,
    pub session_id: Option<String>,
    pub kind: String,
    pub outcome: String,
    pub reason: Option<String>,
}

/// What [`Tx::prune`] removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pruned {
    pub results: usize,
    pub log_rows: usize,
}

pub struct Store {
    /// `None` once the store was closed.
    conn: Mutex<Option<Connection>>,
    /// See [`Self::command_order`].
    order: Mutex<()>,
}

impl Store {
    /// Opens the store at `path`, creating the file and its tables when they are missing.
    ///
    /// `skew_tolerance_ms` is written when the store is created and never changes: opening an
    /// existing store with another value is refused, because a larger tolerance after nonces were
    /// pruned would make an expired command current again.
    pub fn open(path: &Path, skew_tolerance_ms: i64) -> Result<Self, StoreError> {
        prepare_private_store_path(path)?;
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        // The mode is reported as a row; an in-memory database answers "memory", which is fine.
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        // A sequence number or nonce that was published and then lost to a power failure would be
        // given out again, so a commit is flushed before it returns.
        conn.execute_batch("PRAGMA synchronous = FULL;")?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(TABLES)?;
        match meta(&tx, META_SCHEMA_VERSION)? {
            None => {
                set_meta(&tx, META_SCHEMA_VERSION, SCHEMA_VERSION)?;
                set_meta(&tx, META_SKEW_TOLERANCE, skew_tolerance_ms)?;
                set_meta(&tx, META_TIME_HIGH_WATER, 0)?;
            }
            Some(found) if found != SCHEMA_VERSION => {
                return Err(StoreError::SchemaVersion { found });
            }
            Some(_) => {
                let stored = meta(&tx, META_SKEW_TOLERANCE)?
                    .ok_or(StoreError::Corrupt("skew_tolerance_ms is missing"))?;
                if stored != skew_tolerance_ms {
                    return Err(StoreError::SkewTolerance {
                        stored,
                        requested: skew_tolerance_ms,
                    });
                }
            }
        }
        tx.commit()?;
        Ok(Self {
            conn: Mutex::new(Some(conn)),
            order: Mutex::new(()),
        })
    }

    /// Held from the transaction of a command until its after-commit work was handed on, so that
    /// this work runs in the order of the commits, and by whoever must not see a command
    /// committed but not yet in its queue. Never taken while a transaction runs.
    // Not `crate::locks`: agent_host/host imports nothing of the app (ADR 0033).
    #[allow(clippy::disallowed_methods)]
    pub(crate) fn command_order(&self) -> MutexGuard<'_, ()> {
        self.order.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `work` in one transaction that takes the write lock at its start, and commits when it
    /// returns `Ok`.
    pub fn transaction<R>(
        &self,
        work: impl FnOnce(&Tx<'_>) -> Result<R, StoreError>,
    ) -> Result<R, StoreError> {
        // Not `crate::locks`: agent_host/host imports nothing of the app (ADR 0033).
        #[allow(clippy::disallowed_methods)]
        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let conn = conn.as_mut().ok_or(StoreError::Closed)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let tx = Tx { tx };
        let result = work(&tx)?;
        tx.tx.commit()?;
        Ok(result)
    }

    /// Closes the connection when the host shuts down: every later transaction fails with
    /// [`StoreError::Closed`], so nothing of this process writes after it.
    pub fn close(&self) {
        // Not `crate::locks`: agent_host/host imports nothing of the app (ADR 0033).
        #[allow(clippy::disallowed_methods)]
        self.conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
    }

    /// The tolerance this store was created with.
    pub fn skew_tolerance_ms(&self) -> Result<i64, StoreError> {
        self.transaction(|tx| tx.skew_tolerance_ms())
    }

    pub fn schema_version(&self) -> Result<i64, StoreError> {
        self.transaction(|tx| {
            meta(&tx.tx, META_SCHEMA_VERSION)?.ok_or(StoreError::Corrupt("schema_version"))
        })
    }

    /// The highest time the host has seen; never lower after it was raised.
    ///
    /// A bad forward clock jump cannot be reset in place without weakening replay protection.
    /// Recover by replacing the store, which also discards its sessions and retained history.
    pub fn time_high_water_ms(&self) -> Result<i64, StoreError> {
        self.transaction(|tx| tx.time_high_water_ms())
    }

    /// Lifts the high-water mark to `now_ms` when that is higher and removes the nonces that can no
    /// longer be replayed. Returns the mark. The mark is deliberately irreversible: after a bad
    /// forward clock jump, replace the store to recover rather than lowering the mark and reviving
    /// expired commands.
    pub fn raise_time(&self, now_ms: i64) -> Result<i64, StoreError> {
        self.transaction(|tx| tx.raise_time(now_ms))
    }

    /// The probe of the tick: writes the time into `meta`, which dirties a page even when the time
    /// did not move, and raises the high-water mark. Returns the mark; an error that
    /// [`StoreError::is_unavailable`] means the store still cannot be written.
    pub fn probe(&self, now_ms: i64) -> Result<i64, StoreError> {
        self.transaction(|tx| {
            set_meta(&tx.tx, META_PROBE, now_ms)?;
            tx.raise_time(now_ms)
        })
    }

    /// Removes retained results, read-only log entries and those of ignored messages older than 30
    /// days.
    pub fn prune(&self) -> Result<Pruned, StoreError> {
        self.transaction(|tx| tx.prune())
    }

    /// Gives the next number of the session and stores the event with one outbox row for each
    /// recipient, in one transaction. `seal` builds the sealed message of that number for one
    /// recipient; if it fails nothing is stored and no number is used.
    pub fn append_event(
        &self,
        session_id: &str,
        kind: &str,
        body: &Value,
        now_ms: i64,
        recipients: &[PeerKey],
        seal: &mut EventSealer<'_>,
    ) -> Result<u64, StoreError> {
        self.transaction(|tx| tx.append_event(session_id, kind, body, now_ms, recipients, seal))
    }

    /// Gives the next result number of `recipient` and stores the result with one outbox row, in
    /// one transaction. The body is kept for the recipient to fetch again (data-model.md).
    pub fn append_result(
        &self,
        recipient: &PeerKey,
        command_type: &str,
        body: &Value,
        now_ms: i64,
        seal: &mut ResultSealer<'_>,
    ) -> Result<u64, StoreError> {
        self.transaction(|tx| tx.append_result(recipient, command_type, body, now_ms, seal))
    }

    /// Up to `limit` events of the session with a number above `after`, in order.
    pub fn events_after(
        &self,
        session_id: &str,
        after: u64,
        limit: u32,
    ) -> Result<Vec<StoredEvent>, StoreError> {
        self.transaction(|tx| tx.events_after(session_id, after, limit))
    }

    /// The number of the last event of the session, 0 when it has none.
    pub fn latest_seq(&self, session_id: &str) -> Result<u64, StoreError> {
        self.transaction(|tx| tx.latest_seq(session_id))
    }

    /// Up to `limit` retained results of `recipient` with a number above `after`, in order.
    pub fn results_after(
        &self,
        recipient: &PeerKey,
        after: u64,
        limit: u32,
    ) -> Result<Vec<StoredResult>, StoreError> {
        self.transaction(|tx| tx.results_after(recipient, after, limit))
    }

    /// Notes a nonce of `sender`; `false` when it is already known (a replay).
    pub fn record_nonce(
        &self,
        sender: &PeerKey,
        nonce: &str,
        expires_at: i64,
    ) -> Result<bool, StoreError> {
        self.transaction(|tx| tx.record_nonce(sender, nonce, expires_at))
    }

    pub fn log_command(
        &self,
        at: i64,
        sender: &PeerKey,
        session_id: Option<&str>,
        kind: &str,
        outcome: &str,
        reason: Option<&str>,
    ) -> Result<i64, StoreError> {
        self.transaction(|tx| tx.log_command(at, sender, session_id, kind, outcome, reason))
    }

    pub fn command_log(&self) -> Result<Vec<LogRow>, StoreError> {
        self.transaction(|tx| tx.command_log())
    }

    /// The messages still to publish, oldest first, that are due at `now_ms`.
    pub fn outbox_due(&self, now_ms: i64, limit: u32) -> Result<Vec<OutboxRow>, StoreError> {
        self.transaction(|tx| tx.outbox_due(now_ms, limit))
    }

    /// The relay took the message: its row is removed. The result body stays.
    pub fn outbox_done(
        &self,
        session_id: &str,
        seq: u64,
        recipient: &PeerKey,
    ) -> Result<(), StoreError> {
        self.transaction(|tx| tx.outbox_done(session_id, seq, recipient))
    }
}

pub(super) fn peer_key(bytes: Vec<u8>) -> Result<PeerKey, StoreError> {
    <[u8; 32]>::try_from(bytes)
        .map(PeerKey)
        .map_err(|_| StoreError::Corrupt("a key is not 32 bytes"))
}

/// Sequence numbers are stored as SQLite integers; a number past `i64::MAX` is never reached.
pub(super) fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(super) fn from_i64(value: i64) -> Result<u64, StoreError> {
    u64::try_from(value).map_err(|_| StoreError::Corrupt("a number is negative"))
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
