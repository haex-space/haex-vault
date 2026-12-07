//! The transcript store of the host (data-model.md, research R5): one SQLite file, one transaction
//! per effect. Everything that must be true together is written through [`Store::transaction`]:
//! giving the next sequence number and appending the event or result with its outbox rows; recording
//! a nonce and applying the command; advancing the time high-water mark and pruning nonces.
//!
//! The store is synchronous. Callers on an async runtime run it on a blocking thread (T015).

use std::fs::{self, OpenOptions};
use std::path::Path;
use std::sync::Mutex;

use haex_crdt::rusqlite::{
    params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior,
};
use serde_json::Value;

use super::store_schema::{SCHEMA_VERSION, TABLES};
use crate::agent_host::protocol::limits::EVENT_VALIDITY_MS;
use crate::agent_host::protocol::seal::PeerKey;

/// How long a retained result, and a read-only entry of the command log, is kept (the validity of
/// a result, contracts/protocol.md).
const RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// The commands that only read. Their log entries and the bodies of their results are small and
/// are kept for [`RETENTION_MS`]; a result page is fetched again, not stored (data-model.md).
const READ_ONLY_COMMANDS: [&str; 4] = ["list", "resultHistory", "history", "output"];

const META_SCHEMA_VERSION: &str = "schema_version";
const META_TIME_HIGH_WATER: &str = "time_high_water_ms";
const META_SKEW_TOLERANCE: &str = "skew_tolerance_ms";

fn prepare_private_store_path(path: &Path) -> Result<(), StoreError> {
    if let Some(folder) = path.parent() {
        set_private_directory(folder)?;
    }
    let file = private_store_file(path)?;
    drop(file);
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        secure_existing_file(Path::new(&sidecar))?;
    }
    Ok(())
}

#[cfg(unix)]
fn set_private_directory(path: &Path) -> Result<(), StoreError> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    // Applying mode at creation avoids a window where newly created transcript directories are
    // readable by other local users. Re-apply it to tighten an existing directory as well.
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

#[cfg(unix)]
fn private_store_file(path: &Path) -> Result<std::fs::File, StoreError> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mut options = OpenOptions::new();
    options
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW);
    let file = options.open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

#[cfg(unix)]
fn secure_existing_file(path: &Path) -> Result<(), StoreError> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(metadata) if !metadata.file_type().is_file() => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "SQLite sidecar is not a regular file",
        )
        .into()),
        Ok(_) => {
            let file = OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(path)?;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
            Ok(())
        }
    }
}

#[cfg(windows)]
fn set_private_directory(path: &Path) -> Result<(), StoreError> {
    fs::create_dir_all(path)?;
    set_owner_only_acl(path, "D:P(A;OICI;FA;;;OW)")
}

#[cfg(windows)]
fn private_store_file(path: &Path) -> Result<std::fs::File, StoreError> {
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)?;
    set_owner_only_acl(path, "D:P(A;;FA;;;OW)")?;
    Ok(file)
}

#[cfg(windows)]
fn secure_existing_file(path: &Path) -> Result<(), StoreError> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(metadata) if !metadata.file_type().is_file() => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "SQLite sidecar is not a regular file",
        )
        .into()),
        Ok(_) => set_owner_only_acl(path, "D:P(A;;FA;;;OW)"),
    }
}

#[cfg(windows)]
fn set_owner_only_acl(path: &Path, sddl: &str) -> Result<(), StoreError> {
    use std::iter;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HLOCAL};
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SetNamedSecurityInfoW,
        SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR,
    };

    let sddl: Vec<u16> = std::ffi::OsStr::new(sddl)
        .encode_wide()
        .chain(iter::once(0))
        .collect();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: the SDDL string is NUL terminated and descriptor is a valid out pointer.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }

    let mut dacl_present = 0;
    let mut dacl = std::ptr::null_mut();
    let mut dacl_defaulted = 0;
    // SAFETY: descriptor was created above; output pointers remain valid for the call.
    let got_dacl = unsafe {
        GetSecurityDescriptorDacl(
            descriptor,
            &mut dacl_present,
            &mut dacl,
            &mut dacl_defaulted,
        )
    };
    if got_dacl == 0 || dacl_present == 0 {
        // SAFETY: LocalFree owns the descriptor returned by the conversion API.
        unsafe { LocalFree(descriptor as HLOCAL) };
        return Err(std::io::Error::last_os_error().into());
    }

    let path: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(iter::once(0))
        .collect();
    // SAFETY: path and descriptor-derived DACL are valid for this call.
    let status = unsafe {
        SetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null_mut(),
        )
    };
    // SAFETY: LocalFree owns the descriptor returned by the conversion API.
    unsafe { LocalFree(descriptor as HLOCAL) };
    if status != ERROR_SUCCESS {
        return Err(std::io::Error::from_raw_os_error(status as i32).into());
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn set_private_directory(path: &Path) -> Result<(), StoreError> {
    fs::create_dir_all(path)?;
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn private_store_file(path: &Path) -> Result<std::fs::File, StoreError> {
    Ok(OpenOptions::new().create(true).write(true).open(path)?)
}

#[cfg(not(any(unix, windows)))]
fn secure_existing_file(_path: &Path) -> Result<(), StoreError> {
    Ok(())
}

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
    #[error("a message could not be sealed: {0}")]
    Seal(String),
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
    conn: Mutex<Connection>,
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
            conn: Mutex::new(conn),
        })
    }

    /// Runs `work` in one transaction that takes the write lock at its start, and commits when it
    /// returns `Ok`.
    pub fn transaction<R>(
        &self,
        work: impl FnOnce(&Tx<'_>) -> Result<R, StoreError>,
    ) -> Result<R, StoreError> {
        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let tx = Tx { tx };
        let result = work(&tx)?;
        tx.tx.commit()?;
        Ok(result)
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

    /// Removes retained results and read-only log entries older than 30 days.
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

    /// The relay did not take the message: it is tried again at `next_try_at`.
    pub fn outbox_retry(
        &self,
        session_id: &str,
        seq: u64,
        recipient: &PeerKey,
        next_try_at: i64,
    ) -> Result<(), StoreError> {
        self.transaction(|tx| tx.outbox_retry(session_id, seq, recipient, next_try_at))
    }

    /// When the next message is due, or `None` when the outbox is empty.
    pub fn outbox_next_try_at(&self) -> Result<Option<i64>, StoreError> {
        self.transaction(|tx| tx.outbox_next_try_at())
    }
}

/// The work of one transaction. Everything the store does is a method here, so that a caller can
/// put several of them in one [`Store::transaction`].
pub struct Tx<'a> {
    pub(super) tx: Transaction<'a>,
}

impl Tx<'_> {
    pub fn skew_tolerance_ms(&self) -> Result<i64, StoreError> {
        meta(&self.tx, META_SKEW_TOLERANCE)?.ok_or(StoreError::Corrupt("skew_tolerance_ms"))
    }

    pub fn time_high_water_ms(&self) -> Result<i64, StoreError> {
        meta(&self.tx, META_TIME_HIGH_WATER)?.ok_or(StoreError::Corrupt("time_high_water_ms"))
    }

    pub fn raise_time(&self, now_ms: i64) -> Result<i64, StoreError> {
        let mark = self.time_high_water_ms()?.max(now_ms);
        set_meta(&self.tx, META_TIME_HIGH_WATER, mark)?;
        // A nonce is needed only while its command could still be accepted: until its expiry plus
        // the tolerance is behind the mark, which never goes back.
        let tolerance = self.skew_tolerance_ms()?;
        let nonce_cutoff = mark.saturating_sub(tolerance);
        self.tx.execute(
            "DELETE FROM nonces WHERE expires_at < ?1",
            params![nonce_cutoff],
        )?;
        Ok(mark)
    }

    pub fn prune(&self) -> Result<Pruned, StoreError> {
        let cutoff = self.time_high_water_ms()?.saturating_sub(RETENTION_MS);
        let results = self
            .tx
            .execute("DELETE FROM results WHERE created_at < ?1", params![cutoff])?;
        let log_rows = self.tx.execute(
            "DELETE FROM command_log WHERE at < ?1 AND outcome = 'accepted' AND type IN (?2, ?3, ?4, ?5)",
            params![
                cutoff,
                READ_ONLY_COMMANDS[0],
                READ_ONLY_COMMANDS[1],
                READ_ONLY_COMMANDS[2],
                READ_ONLY_COMMANDS[3]
            ],
        )?;
        Ok(Pruned { results, log_rows })
    }

    pub fn append_event(
        &self,
        session_id: &str,
        kind: &str,
        body: &Value,
        now_ms: i64,
        recipients: &[PeerKey],
        seal: &mut EventSealer<'_>,
    ) -> Result<u64, StoreError> {
        let seq = self.next_event_seq(session_id)?;
        self.tx.execute(
            "INSERT INTO events (session_id, seq, type, body, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session_id, to_i64(seq), kind, serde_json::to_string(body)?, now_ms],
        )?;
        for recipient in recipients {
            let sealed = seal(seq, recipient).map_err(StoreError::Seal)?;
            self.insert_outbox(session_id, seq, recipient, &sealed, now_ms)?;
        }
        Ok(seq)
    }

    pub fn append_result(
        &self,
        recipient: &PeerKey,
        command_type: &str,
        body: &Value,
        now_ms: i64,
        seal: &mut ResultSealer<'_>,
    ) -> Result<u64, StoreError> {
        let seq = self.next_result_seq(recipient)?;
        let retained = retained_result_body(command_type, body);
        self.tx.execute(
            "INSERT INTO results (recipient, seq, command_type, body, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![recipient.0.as_slice(), to_i64(seq), command_type, serde_json::to_string(&retained)?, now_ms],
        )?;
        let sealed = seal(seq).map_err(StoreError::Seal)?;
        self.insert_outbox("", seq, recipient, &sealed, now_ms)?;
        Ok(seq)
    }

    pub fn events_after(
        &self,
        session_id: &str,
        after: u64,
        limit: u32,
    ) -> Result<Vec<StoredEvent>, StoreError> {
        let mut statement = self.tx.prepare(
            "SELECT seq, type, body, created_at FROM events \
             WHERE session_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
        )?;
        let rows = statement.query_map(params![session_id, to_i64(after), limit], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get(1)?,
                row.get::<_, String>(2)?,
                row.get(3)?,
            ))
        })?;
        rows.map(|row| {
            let (seq, kind, body, created_at) = row?;
            Ok(StoredEvent {
                seq: from_i64(seq)?,
                kind,
                body: serde_json::from_str(&body)?,
                created_at,
            })
        })
        .collect()
    }

    pub fn latest_seq(&self, session_id: &str) -> Result<u64, StoreError> {
        let last: Option<i64> = self
            .tx
            .query_row(
                "SELECT MAX(seq) FROM events WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        last.map_or(Ok(0), from_i64)
    }

    pub fn results_after(
        &self,
        recipient: &PeerKey,
        after: u64,
        limit: u32,
    ) -> Result<Vec<StoredResult>, StoreError> {
        let mut statement = self.tx.prepare(
            "SELECT seq, command_type, body, created_at FROM results \
             WHERE recipient = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
        )?;
        let rows = statement.query_map(
            params![recipient.0.as_slice(), to_i64(after), limit],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get(1)?,
                    row.get::<_, String>(2)?,
                    row.get(3)?,
                ))
            },
        )?;
        rows.map(|row| {
            let (seq, command_type, body, created_at) = row?;
            Ok(StoredResult {
                seq: from_i64(seq)?,
                command_type,
                body: serde_json::from_str(&body)?,
                created_at,
            })
        })
        .collect()
    }

    pub fn record_nonce(
        &self,
        sender: &PeerKey,
        nonce: &str,
        expires_at: i64,
    ) -> Result<bool, StoreError> {
        let inserted = self.tx.execute(
            "INSERT OR IGNORE INTO nonces (sender, nonce, expires_at) VALUES (?1, ?2, ?3)",
            params![sender.0.as_slice(), nonce, expires_at],
        )?;
        Ok(inserted == 1)
    }

    pub fn contains_nonce(&self, sender: &PeerKey, nonce: &str) -> Result<bool, StoreError> {
        self.tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM nonces WHERE sender = ?1 AND nonce = ?2)",
                params![sender.0.as_slice(), nonce],
                |row| row.get(0),
            )
            .map_err(StoreError::from)
    }

    /// Runs handler work in a savepoint, rolling back its writes when `keep` rejects the reply.
    pub fn handler_savepoint<R>(
        &self,
        work: impl FnOnce() -> Result<R, StoreError>,
        keep: impl FnOnce(&R) -> bool,
    ) -> Result<R, StoreError> {
        self.tx.execute_batch("SAVEPOINT agent_host_handler")?;
        let value = work()?;
        if !keep(&value) {
            self.tx
                .execute_batch("ROLLBACK TO agent_host_handler; RELEASE agent_host_handler")?;
        } else {
            self.tx.execute_batch("RELEASE agent_host_handler")?;
        }
        Ok(value)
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
        self.tx.execute(
            "INSERT INTO command_log (at, sender, session_id, type, outcome, reason) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![at, sender.0.as_slice(), session_id, kind, outcome, reason],
        )?;
        Ok(self.tx.last_insert_rowid())
    }

    pub fn command_log(&self) -> Result<Vec<LogRow>, StoreError> {
        let mut statement = self.tx.prepare(
            "SELECT id, at, sender, session_id, type, outcome, reason FROM command_log ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Vec<u8>>(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })?;
        rows.map(|row| {
            let (id, at, sender, session_id, kind, outcome, reason) = row?;
            Ok(LogRow {
                id,
                at,
                sender: peer_key(sender)?,
                session_id,
                kind,
                outcome,
                reason,
            })
        })
        .collect()
    }

    pub fn outbox_due(&self, now_ms: i64, limit: u32) -> Result<Vec<OutboxRow>, StoreError> {
        let mut statement = self.tx.prepare(
            "SELECT session_id, seq, recipient, sealed, expires_at, attempts, next_try_at FROM outbox \
             WHERE next_try_at <= ?1 ORDER BY next_try_at, session_id, seq, recipient LIMIT ?2",
        )?;
        let rows = statement.query_map(params![now_ms, limit], outbox_columns)?;
        rows.map(|row| {
            let (session_id, seq, recipient, sealed, expires_at, attempts, next_try_at) = row?;
            Ok(OutboxRow {
                session_id,
                seq: from_i64(seq)?,
                recipient: peer_key(recipient)?,
                sealed,
                expires_at,
                attempts: u32::try_from(attempts).map_err(|_| StoreError::Corrupt("attempts"))?,
                next_try_at,
            })
        })
        .collect()
    }

    pub fn outbox_done(
        &self,
        session_id: &str,
        seq: u64,
        recipient: &PeerKey,
    ) -> Result<(), StoreError> {
        self.tx.execute(
            "DELETE FROM outbox WHERE session_id = ?1 AND seq = ?2 AND recipient = ?3",
            params![session_id, to_i64(seq), recipient.0.as_slice()],
        )?;
        Ok(())
    }

    pub fn outbox_retry(
        &self,
        session_id: &str,
        seq: u64,
        recipient: &PeerKey,
        next_try_at: i64,
    ) -> Result<(), StoreError> {
        self.tx.execute(
            "UPDATE outbox SET attempts = attempts + 1, next_try_at = ?4 \
             WHERE session_id = ?1 AND seq = ?2 AND recipient = ?3",
            params![session_id, to_i64(seq), recipient.0.as_slice(), next_try_at],
        )?;
        Ok(())
    }

    pub fn outbox_next_try_at(&self) -> Result<Option<i64>, StoreError> {
        Ok(self
            .tx
            .query_row("SELECT MIN(next_try_at) FROM outbox", [], |row| row.get(0))?)
    }

    fn insert_outbox(
        &self,
        session_id: &str,
        seq: u64,
        recipient: &PeerKey,
        sealed: &[u8],
        now_ms: i64,
    ) -> Result<(), StoreError> {
        self.tx.execute(
            "INSERT INTO outbox (session_id, seq, recipient, sealed, expires_at, attempts, next_try_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![
                session_id,
                to_i64(seq),
                recipient.0.as_slice(),
                sealed,
                now_ms.saturating_add(EVENT_VALIDITY_MS),
                now_ms
            ],
        )?;
        Ok(())
    }

    fn next_event_seq(&self, session_id: &str) -> Result<u64, StoreError> {
        let next: Option<i64> = self
            .tx
            .query_row(
                "SELECT next_seq FROM event_streams WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;
        let seq = next.map_or(Ok(1), from_i64)?;
        self.tx.execute(
            "INSERT INTO event_streams (session_id, next_seq) VALUES (?1, ?2) \
             ON CONFLICT(session_id) DO UPDATE SET next_seq = excluded.next_seq",
            params![session_id, to_i64(seq + 1)],
        )?;
        Ok(seq)
    }

    fn next_result_seq(&self, recipient: &PeerKey) -> Result<u64, StoreError> {
        let next: Option<i64> = self
            .tx
            .query_row(
                "SELECT next_seq FROM result_streams WHERE recipient = ?1",
                params![recipient.0.as_slice()],
                |row| row.get(0),
            )
            .optional()?;
        let seq = next.map_or(Ok(1), from_i64)?;
        self.tx.execute(
            "INSERT INTO result_streams (recipient, next_seq) VALUES (?1, ?2) \
             ON CONFLICT(recipient) DO UPDATE SET next_seq = excluded.next_seq",
            params![recipient.0.as_slice(), to_i64(seq + 1)],
        )?;
        Ok(seq)
    }
}

type OutboxColumns = (String, i64, Vec<u8>, Vec<u8>, i64, i64, i64);

fn outbox_columns(row: &Row<'_>) -> haex_crdt::rusqlite::Result<OutboxColumns> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
    ))
}

/// What of a result's body the store retains: all of it, except for the commands that only read,
/// whose page is fetched again with a fresh nonce. Of those it keeps the outcome, the reason and
/// the cursor (data-model.md).
fn retained_result_body(command_type: &str, body: &Value) -> Value {
    if !READ_ONLY_COMMANDS.contains(&command_type) {
        return body.clone();
    }
    let mut kept = serde_json::Map::new();
    for field in ["of", "outcome", "reason"] {
        if let Some(value) = body.get(field) {
            kept.insert(field.to_owned(), value.clone());
        }
    }
    let data = body.get("data");
    let cursor = ["nextCursor", "nextAfter"]
        .into_iter()
        .find_map(|name| data.and_then(|d| d.get(name)).map(|v| (name, v.clone())));
    if let Some((name, value)) = cursor {
        kept.insert("data".to_owned(), serde_json::json!({ name: value }));
    }
    Value::Object(kept)
}

fn meta(conn: &Connection, key: &str) -> Result<Option<i64>, StoreError> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()?;
    value
        .map(|text| text.parse().map_err(|_| StoreError::Corrupt("meta value")))
        .transpose()
}

fn set_meta(conn: &Connection, key: &str, value: i64) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value.to_string()],
    )?;
    Ok(())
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
