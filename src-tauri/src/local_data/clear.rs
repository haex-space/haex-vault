//! The guard of every deletion (spec 112 R7). A deletion starts here: [`authorize`] looks the kind up in
//! the registry and refuses a protected or unknown one before any other code of a deletion runs. No
//! function of this module takes a table name or a path; a deletion works on a kind, so there is no
//! route that reaches the data of a protected kind.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use haex_crdt::rusqlite::{self, Connection};
use haex_crdt::Database;

use super::clear_folders::{hidden_name, hide, remove, restore};
use super::clear_tables::{
    cascade_reach, checkpoint_truncate, compact, delete_rows, tables_of_with,
};
use super::extension_kinds::{self, Declarations};
use super::folders::{LocalFolder, Roots};
use super::owner::Owner;
use super::registry::{class_of, scope_of};
use super::report::{LocalDataLeft, LocalDataReport};
use super::scan::{folder_bytes, table_bytes};
use super::{barrier, Class, KindId, Scope};
use crate::error::{HaexError, Result};

/// Why a deletion was refused. Nothing was changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The id names no kind.
    NotFound(String),
    /// The kind is protected: deleting it would break the app or its encryption.
    Protected(String),
    /// The kind is at own risk and the person has not acknowledged the warning (spec 112 FR-015).
    NeedsAcknowledgement(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "there is no kind of device data called {id}"),
            Self::Protected(id) => write!(f, "{id} is protected and cannot be deleted"),
            Self::NeedsAcknowledgement(id) => write!(
                f,
                "{id} is deleted only at the person's own risk, after they acknowledge the warning"
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// A kind that may be deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clearable {
    pub kind: KindId,
    pub scope: Scope,
}

/// The first line of every deletion: the kind must exist and be clearable. See [`authorize_at_risk`]
/// for an at-own-risk kind.
pub fn authorize(id: &str) -> std::result::Result<Clearable, Refusal> {
    authorize_at_risk(id, false)
}

/// [`authorize`], and an at-own-risk kind passes too when `acknowledged` says the person ticked its
/// warning (spec 112 FR-015); without it, it is refused before anything runs.
pub fn authorize_at_risk(id: &str, acknowledged: bool) -> std::result::Result<Clearable, Refusal> {
    let kind = KindId::new(id);
    match class_of(&kind) {
        None => Err(Refusal::NotFound(id.to_owned())),
        Some(Class::Protected) => Err(Refusal::Protected(id.to_owned())),
        Some(Class::AtOwnRisk) if !acknowledged => {
            Err(Refusal::NeedsAcknowledgement(id.to_owned()))
        }
        Some(Class::Clearable | Class::AtOwnRisk) => {
            let scope = scope_of(&kind).ok_or_else(|| Refusal::NotFound(id.to_owned()))?;
            Ok(Clearable { kind, scope })
        }
    }
}

impl From<Refusal> for HaexError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::NotFound(kind_id) => Self::LocalDataNotFound { kind_id },
            Refusal::Protected(kind_id) => Self::LocalDataProtected { kind_id },
            Refusal::NeedsAcknowledgement(kind_id) => {
                Self::LocalDataNeedsAcknowledgement { kind_id }
            }
        }
    }
}

/// What a deletion needs from its surroundings; a test replaces the parts that touch the disk's free
/// space, the checkpoint and the clock.
pub struct ClearEnv<'a> {
    pub db: &'a Database,
    pub roots: &'a Roots,
    /// What the tables of a kind take in the vault file.
    pub table_bytes: &'a dyn Fn(&Database, &[String]) -> Result<u64>,
    /// Free bytes of the volume holding a path, `None` when unknown.
    pub free_space: &'a dyn Fn(&Path) -> Option<u64>,
    /// `PRAGMA wal_checkpoint(TRUNCATE)`: whether it was blocked.
    pub checkpoint: &'a dyn Fn(&Connection) -> rusqlite::Result<bool>,
    pub wait: &'a dyn Fn(Duration),
}

fn system_free_space(path: &Path) -> Option<u64> {
    crate::files::local::drives::space(path).map(|(_, free)| free)
}

fn sleep(duration: Duration) {
    std::thread::sleep(duration);
}

impl<'a> ClearEnv<'a> {
    /// The real free space, checkpoint and clock.
    pub fn standard(db: &'a Database, roots: &'a Roots) -> Self {
        Self {
            db,
            roots,
            table_bytes: &table_total,
            free_space: &system_free_space,
            checkpoint: &checkpoint_truncate,
            wait: &sleep,
        }
    }
}

/// The raw connection of the vault: `PRAGMA` and `VACUUM` cannot run in a CRDT transaction, which is the
/// one reason `storage/maintenance.rs` uses it too.
#[allow(clippy::disallowed_methods)]
pub(super) fn raw<R>(
    db: &Database,
    f: impl FnOnce(&Connection) -> rusqlite::Result<R>,
) -> Result<R> {
    Ok(db.with_connection(|conn| Ok(f(conn)?))?)
}

fn io_error(error: std::io::Error) -> HaexError {
    HaexError::Io {
        reason: error.to_string(),
    }
}

/// The extensions' declarations when `kind` is one of an extension's kinds; the kinds of the app do
/// not depend on them.
fn declarations_for(db: &Database, kind: &KindId) -> Result<Declarations> {
    if kind.extension_id().is_some() {
        extension_kinds::load(db)
    } else {
        Ok(Declarations::default())
    }
}

/// The refusals that only an extension's kind has, checked before anything runs (spec 112 FR-015):
/// a development version of the extension is loaded (its tables carry the same prefix, but it runs
/// under an id of its own that the deletion cannot quiesce), and the clearable kind's tables
/// would take undeclared tables with them through a foreign key that cascades. Both are refused as
/// busy, with the reason, and change nothing.
fn guard_extension(db: &Database, target: &Clearable, tables: &[String]) -> Result<()> {
    let Some(extension) = target.kind.extension_id() else {
        return Ok(());
    };
    let busy = |reason: String| HaexError::LocalDataBusy {
        kind_id: target.kind.to_string(),
        reason,
    };
    if extension_kinds::dev_version_loaded(db, extension)? {
        return Err(busy(
            "a development version of this extension is loaded; unload it first".to_owned(),
        ));
    }
    if target.kind.is_extension_cache() {
        let reached = raw(db, |conn| cascade_reach(conn, tables))?;
        if !reached.is_empty() {
            return Err(busy(format!(
                "deleting it would also change {}, which the author did not mark as safe to delete; \
                 delete the data of the extension at your own risk instead",
                reached.join(", ")
            )));
        }
    }
    Ok(())
}

/// What the folders of a kind take.
fn folder_total(folders: &[PathBuf]) -> Result<u64> {
    folders.iter().try_fold(0u64, |total, folder| {
        folder_bytes(folder)
            .map(|bytes| total.saturating_add(bytes))
            .map_err(io_error)
    })
}

/// Both names count while a folder is staged, so bytes left under `.deleting` are not reported freed.
fn accounted_folders(folders: &[PathBuf]) -> Vec<PathBuf> {
    folders
        .iter()
        .flat_map(|folder| [folder.clone(), hidden_name(folder)])
        .collect()
}

/// What the tables of a kind take in the vault file.
fn table_total(db: &Database, tables: &[String]) -> Result<u64> {
    let names: Vec<&str> = tables.iter().map(String::as_str).collect();
    raw(db, |conn| table_bytes(conn, &names))
}

/// Deletes one kind that [`authorize`] let through, and says what it freed.
///
/// The order keeps a kind whole or gone: the owner is asked first (busy refuses at once and nothing
/// changes), the folders are moved aside, the rows go in one transaction (if that fails the folders are
/// moved back), then the moved folders are removed and the vault file is compacted. An owner that
/// clears its own files (a writer holds them open) replaces the move aside.
pub fn clear_kind(
    env: &ClearEnv<'_>,
    target: &Clearable,
    owner: Option<&dyn Owner>,
) -> Result<LocalDataReport> {
    let barrier = barrier::begin(&target.kind)?;
    clear_kind_held(env, target, owner, &barrier)
}

/// [`clear_kind`] for a caller that already holds the barrier of the kind, so it can reserve the kind
/// before it waits for something else (an extension's backend calls to drain). The barrier stays with
/// the caller until the deletion is over.
pub fn clear_kind_held(
    env: &ClearEnv<'_>,
    target: &Clearable,
    owner: Option<&dyn Owner>,
    _barrier: &barrier::Clearing,
) -> Result<LocalDataReport> {
    if let Some(reason) = owner.and_then(|owner| owner.busy()) {
        return Err(HaexError::LocalDataBusy {
            kind_id: target.kind.to_string(),
            reason,
        });
    }
    let folders: Vec<PathBuf> = LocalFolder::ALL
        .iter()
        .filter(|folder| folder.kind() == target.kind)
        .filter_map(|folder| folder.path(env.roots))
        .collect();
    let declarations = declarations_for(env.db, &target.kind)?;
    let tables = raw(env.db, |conn| {
        let mut tables = tables_of_with(conn, &target.kind, &declarations)?;
        if let Some(owner) = owner {
            tables.extend(owner.extra_tables(conn)?);
        }
        Ok(tables)
    })?;
    guard_extension(env.db, target, &tables)?;
    let before_folders = folder_total(&accounted_folders(&folders))?;
    let before_tables = (env.table_bytes)(env.db, &tables)?;

    if let Some(owner) = owner {
        if let Err(error) = owner.before() {
            owner.after();
            return Err(error);
        }
    }
    let outcome = run(env, target, owner, &folders, &tables);
    if let Some(owner) = owner {
        owner.after();
    }
    let outcome = outcome?;

    let mut measurement_errors = Vec::new();
    let after_folders = match folder_total(&accounted_folders(&folders)) {
        Ok(bytes) => Some(bytes),
        Err(error) => {
            measurement_errors.push(error.to_string());
            None
        }
    };
    let after_tables = match (env.table_bytes)(env.db, &tables) {
        Ok(bytes) => Some(bytes),
        Err(error) => {
            measurement_errors.push(error.to_string());
            None
        }
    };
    let freed_bytes = after_folders
        .map_or(0, |after| before_folders.saturating_sub(after))
        .saturating_add(after_tables.map_or(0, |after| before_tables.saturating_sub(after)));
    Ok(LocalDataReport {
        kind_id: target.kind.to_string(),
        scope: target.scope,
        freed_bytes,
        compacted: outcome.compacted,
        needs_bytes: outcome.needs_bytes,
        left: outcome.left,
        measurement_error: (!measurement_errors.is_empty()).then(|| measurement_errors.join("; ")),
    })
}

/// Deletes some of the rows of a kind with `delete`, which the owner of the kind supplies, then compacts
/// the vault file like [`clear_kind`] does, and says what the tables of the kind gave back. For a kind
/// whose rows a person deletes one by one (a self-test run, spec 111 SC-014); the folders are not touched.
pub fn clear_rows(
    env: &ClearEnv<'_>,
    target: &Clearable,
    delete: &dyn Fn(&Connection) -> rusqlite::Result<()>,
) -> Result<LocalDataReport> {
    let _barrier = barrier::begin(&target.kind)?;
    let declarations = declarations_for(env.db, &target.kind)?;
    let tables = raw(env.db, |conn| {
        tables_of_with(conn, &target.kind, &declarations)
    })?;
    let before = (env.table_bytes)(env.db, &tables);
    raw(env.db, delete)?;
    let (vault_bytes, room) = vault_file_room(env);
    let compaction = raw(env.db, |conn| {
        Ok(compact(conn, vault_bytes, room, env.checkpoint, env.wait))
    })?;
    let after = (env.table_bytes)(env.db, &tables);
    let (freed_bytes, measurement_error) = match (before, after) {
        (Ok(before), Ok(after)) => (before.saturating_sub(after), None),
        (Err(error), _) | (_, Err(error)) => (0, Some(error.to_string())),
    };
    Ok(LocalDataReport {
        kind_id: target.kind.to_string(),
        scope: target.scope,
        freed_bytes,
        measurement_error,
        compacted: compaction.compacted,
        needs_bytes: compaction.needs_bytes,
        left: compaction.left,
    })
}

struct Outcome {
    compacted: bool,
    needs_bytes: Option<u64>,
    left: Vec<LocalDataLeft>,
}

impl Outcome {
    /// Nothing was deleted and nothing in the vault file changed.
    fn refused(left: LocalDataLeft) -> Self {
        Self {
            compacted: true,
            needs_bytes: None,
            left: vec![left],
        }
    }
}

fn run(
    env: &ClearEnv<'_>,
    target: &Clearable,
    owner: Option<&dyn Owner>,
    folders: &[PathBuf],
    tables: &[String],
) -> Result<Outcome> {
    let mut hidden = Vec::new();
    match owner.and_then(|owner| owner.clear_files(folders)) {
        Some(Ok(())) => {}
        Some(Err(error)) => {
            return Ok(Outcome::refused(LocalDataLeft {
                what: target.kind.to_string(),
                why: error.to_string(),
            }));
        }
        None => match hide(folders) {
            Ok(moved) => hidden = moved,
            Err(left) => return Ok(Outcome::refused(left)),
        },
    }

    if !owner.is_some_and(|owner| owner.clears_tables()) {
        if let Err(error) = raw(env.db, |conn| delete_rows(conn, tables)) {
            let stuck = restore(&hidden);
            if !stuck.is_empty() {
                log::warn!(
                    "local data: could not restore {} folder(s) after a failed deletion",
                    stuck.len()
                );
            }
            return Err(error);
        }
    }

    let mut left = remove(&hidden);
    if tables.is_empty() {
        return Ok(Outcome {
            compacted: true,
            needs_bytes: None,
            left,
        });
    }
    let (vault_bytes, room) = vault_file_room(env);
    let compaction = match raw(env.db, |conn| {
        Ok(compact(conn, vault_bytes, room, env.checkpoint, env.wait))
    }) {
        Ok(compaction) => compaction,
        Err(error) => {
            left.push(LocalDataLeft {
                what: "vault file".to_owned(),
                why: format!("compaction could not start: {error}"),
            });
            return Ok(Outcome {
                compacted: false,
                needs_bytes: None,
                left,
            });
        }
    };
    left.extend(compaction.left);
    Ok(Outcome {
        compacted: compaction.compacted,
        needs_bytes: compaction.needs_bytes,
        left,
    })
}

/// The size of the vault file with its write-ahead log, and the free bytes of its volume.
fn vault_file_room(env: &ClearEnv<'_>) -> (u64, Option<u64>) {
    let Some(vault) = env.roots.vault.as_deref() else {
        return (0, None);
    };
    let database = env.roots.vaults.database(vault);
    let mut wal = database.clone().into_os_string();
    wal.push("-wal");
    let bytes = folder_bytes(&database)
        .unwrap_or(0)
        .saturating_add(folder_bytes(Path::new(&wal)).unwrap_or(0));
    (bytes, (env.free_space)(&env.roots.vaults.folder(vault)))
}
