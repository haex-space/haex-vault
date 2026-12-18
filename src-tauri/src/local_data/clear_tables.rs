//! The table half of a deletion (spec 112 R4): the rows of a kind go in one transaction, then the vault
//! file is compacted so no deleted content stays in unused pages or in the write-ahead log.
//!
//! This runs on the raw connection (`Database::with_connection`, as `storage/maintenance.rs` does)
//! because `PRAGMA` and `VACUUM` cannot run inside a CRDT transaction. The tables are `_no_sync` tables:
//! they have no triggers of the CRDT and nothing of them syncs.

use std::time::Duration;

use haex_crdt::rusqlite::{self, Connection};

use super::extension_kinds::Declarations;
use super::registry::kind_of_table_with;
use super::report::LocalDataLeft;
use super::scan::Read;
use super::KindId;

/// How often a busy checkpoint is tried, and how long to wait before each retry.
const CHECKPOINT_WAITS: [Duration; 3] = [
    Duration::from_millis(50),
    Duration::from_millis(150),
    Duration::from_millis(400),
];

/// The tables outside `tables` that deleting every row of `tables` changes through a foreign key
/// that cascades, nulls or defaults (a child of a child counts too). The writer enforces foreign
/// keys, so such a child loses rows without being named in the deletion.
pub fn cascade_reach(conn: &Connection, tables: &[String]) -> rusqlite::Result<Vec<String>> {
    let mut edges: Vec<(String, String)> = Vec::new();
    for child in conn.names("SELECT name FROM sqlite_master WHERE type = 'table'")? {
        let mut statement =
            conn.prepare("SELECT \"table\", on_delete FROM pragma_foreign_key_list(?1)")?;
        let rows = statement.query_map([&child], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (parent, on_delete) = row?;
            if matches!(
                on_delete.to_ascii_uppercase().as_str(),
                "CASCADE" | "SET NULL" | "SET DEFAULT"
            ) {
                edges.push((parent.to_ascii_lowercase(), child.clone()));
            }
        }
    }
    let mut reached: Vec<String> = tables.iter().map(|t| t.to_ascii_lowercase()).collect();
    let mut outside: Vec<String> = Vec::new();
    let mut grew = true;
    while grew {
        grew = false;
        for (parent, child) in &edges {
            let lower = child.to_ascii_lowercase();
            if reached.contains(parent) && !reached.contains(&lower) {
                reached.push(lower);
                outside.push(child.clone());
                grew = true;
            }
        }
    }
    outside.sort();
    Ok(outside)
}

/// The device-local tables of `kind` that exist in this vault, as if no extension declared a table
/// safe to delete. For the kinds of the app; an extension's kinds need [`tables_of_with`].
pub fn tables_of(conn: &impl Read, kind: &KindId) -> rusqlite::Result<Vec<String>> {
    tables_of_with(conn, kind, &Declarations::default())
}

/// The device-local tables of `kind` that exist in this vault, with the extensions' declarations
/// deciding which of an extension's two kinds a table is in (spec 112 R6).
pub fn tables_of_with(
    conn: &impl Read,
    kind: &KindId,
    declarations: &Declarations,
) -> rusqlite::Result<Vec<String>> {
    Ok(conn
        .names("SELECT name FROM sqlite_master WHERE type = 'table'")?
        .into_iter()
        .filter(|name| kind_of_table_with(name, declarations).as_ref() == Some(kind))
        .collect())
}

/// Deletes every row of `tables` in one transaction: all of them go, or none does. `secure_delete` is
/// turned on first (it already is for an open vault), so the content is overwritten in its page.
pub fn delete_rows(conn: &Connection, tables: &[String]) -> rusqlite::Result<()> {
    if tables.is_empty() {
        return Ok(());
    }
    conn.execute_batch("PRAGMA secure_delete = ON;")?;
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let result = (|| {
        // The order of the tables does not matter: a reference between them is checked at the commit.
        conn.execute_batch("PRAGMA defer_foreign_keys = ON")?;
        for table in tables {
            if table.contains('"') {
                return Err(rusqlite::Error::InvalidParameterName(table.clone()));
            }
            conn.execute(&format!("DELETE FROM \"{table}\""), [])?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => conn.execute_batch("COMMIT").inspect_err(|_| {
            let _ = conn.execute_batch("ROLLBACK");
        }),
        Err(error) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(error)
        }
    }
}

/// How the compaction went.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Compaction {
    /// `VACUUM` and the checkpoint both finished.
    pub compacted: bool,
    /// The room `VACUUM` needs, when it was skipped for want of it.
    pub needs_bytes: Option<u64>,
    pub left: Vec<LocalDataLeft>,
}

/// `VACUUM`, then a checkpoint that folds the write-ahead log in and truncates it.
///
/// `VACUUM` writes a copy of the file, so it needs up to `vault_bytes` free: with less (`free_space`
/// known and smaller) it is skipped and `needs_bytes` says how much, the rows stay deleted. The
/// checkpoint still runs, it needs no room. A checkpoint that stays busy after the retries is reported
/// in `left`: old pages may remain in the `-wal` until other readers close.
/// `checkpoint` answers whether the checkpoint was blocked.
pub fn compact(
    conn: &Connection,
    vault_bytes: u64,
    free_space: Option<u64>,
    checkpoint: &dyn Fn(&Connection) -> rusqlite::Result<bool>,
    wait: &dyn Fn(Duration),
) -> Compaction {
    let mut out = Compaction::default();
    let mut vacuumed = false;
    if free_space.is_some_and(|free| free < vault_bytes) {
        out.needs_bytes = Some(vault_bytes);
    } else {
        match conn.execute_batch("VACUUM;") {
            Ok(()) => vacuumed = true,
            Err(error) => out.left.push(LocalDataLeft {
                what: "vault file".to_owned(),
                why: format!("compaction failed: {error}"),
            }),
        }
    }

    let mut folded = false;
    for delay in std::iter::once(None).chain(CHECKPOINT_WAITS.iter().map(Some)) {
        if let Some(delay) = delay {
            wait(*delay);
        }
        match checkpoint(conn) {
            Ok(false) => {
                folded = true;
                break;
            }
            Ok(true) => {}
            Err(error) => {
                out.left.push(LocalDataLeft {
                    what: "write-ahead log".to_owned(),
                    why: format!("checkpoint failed: {error}"),
                });
                break;
            }
        }
    }
    if !folded && out.left.iter().all(|left| left.what != "write-ahead log") {
        out.left.push(LocalDataLeft {
            what: "write-ahead log".to_owned(),
            why: "other readers keep it busy; old pages may remain in it until they close"
                .to_owned(),
        });
    }
    out.compacted = vacuumed && folded;
    out
}

/// The real checkpoint: `true` when it was blocked.
pub fn checkpoint_truncate(conn: &Connection) -> rusqlite::Result<bool> {
    let busy: i64 = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
    Ok(busy != 0)
}
