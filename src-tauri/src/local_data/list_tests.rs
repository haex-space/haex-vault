//! The list of the device-local data (spec 112, T013): a vault with rows in several kinds and files in
//! the managed folders gives every kind with its size, the sizes add up, and what no variant names is
//! listed as other files.

// The test fills tables of a migrated vault directly: a `_no_sync` table has no write path of its own
// in the test, and it reads `sqlite_master` to know the columns.
#![allow(clippy::disallowed_methods)]

use std::fs;
use std::path::Path;
use std::sync::Arc;

use haex_crdt::rusqlite::Connection;
use haex_crdt::{Database, DatabaseConfig, SqlCipherKey, TestSigner};

use super::folders::{LocalFolder, Roots, SELF_TEST_REPORTS_FOLDER};
use super::overview::{assemble, folder_facts, table_facts, LocalDataKind, LocalDataOverview};
use super::scan::free_in_file;
use super::{Class, Scope};
use crate::identity::{
    haex_migration_source, installation_id_path, HaexBootstrap, HAEX_TRIGGER_VERSION,
};
use crate::instances::vault_paths::VaultPaths;

pub(super) const VAULT: &str = "list-test";
const EXTENSION_KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

/// A migrated vault in the folder layout the app uses: `<data>/vaults/<VAULT>/vault.db`.
pub(super) fn open_vault(paths: &VaultPaths) -> Database {
    let folder = paths.folder(VAULT);
    fs::create_dir_all(&folder).expect("vault folder");
    Database::open(DatabaseConfig {
        path: paths.database(VAULT),
        key: SqlCipherKey::new("list-test"),
        create_if_missing: true,
        bootstrap: Arc::new(HaexBootstrap::new(installation_id_path(&folder))),
        signature_provider: Arc::new(TestSigner::new(&uuid::Uuid::new_v4().to_string())),
        migration_source: haex_migration_source(),
        trigger_version: HAEX_TRIGGER_VERSION,
        max_transaction_bytes: haex_crdt::MAX_CRDT_TRANSACTION_BYTES,
        max_value_bytes: haex_crdt::MAX_VALUE_BYTES,
        hold_limits: haex_crdt::HoldLimits::default(),
        hold_policy: std::sync::Arc::new(haex_crdt::NoHoldPolicy),
    })
    .expect("open the test vault")
}

/// Puts one row into `table`, giving each NOT NULL column without a default a value of its type.
pub(super) fn insert_row(conn: &Connection, table: &str) {
    insert_rows(conn, table, 1, "a");
}

/// Puts `count` rows into `table`. Every NOT NULL column without a default gets a value of its type that
/// differs from row to row; a text starts with `marker` and carries about 800 bytes, a blob 600, so many
/// rows take pages.
pub(super) fn insert_rows(conn: &Connection, table: &str, count: usize, marker: &str) {
    conn.execute_batch("PRAGMA foreign_keys = OFF;")
        .expect("foreign keys off");
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info(\"{table}\")"))
        .expect("table info");
    let columns: Vec<(String, String)> = stmt
        .query_map([], |row| {
            let name: String = row.get(1)?;
            let kind: String = row.get(2)?;
            let not_null: bool = row.get(3)?;
            let default: Option<String> = row.get(4)?;
            Ok((name, kind, not_null && default.is_none()))
        })
        .expect("columns")
        .map(|column| column.expect("column"))
        .filter(|(_, _, needs)| *needs)
        .map(|(name, kind, _)| (format!("\"{name}\""), kind.to_ascii_uppercase()))
        .collect();
    for i in 0..count {
        let (names, values): (Vec<_>, Vec<_>) = columns
            .iter()
            .map(|(name, kind)| {
                let value = if table == "pending_links_no_sync" && name == "\"role\"" {
                    "'main'".to_owned()
                } else if table == "pending_links_no_sync" && name == "\"state\"" {
                    "'transferring'".to_owned()
                } else if kind.contains("INT") {
                    (i + 1).to_string()
                } else if kind.contains("BLOB") {
                    if matches!(
                        name.as_str(),
                        "\"device_secret\""
                            | "\"device_pubkey\""
                            | "\"endpoint_secret\""
                            | "\"endpoint_id\""
                            | "\"privkey\""
                            | "\"key\""
                            | "\"link_id\""
                            | "\"host_endpoint\""
                            | "\"resume_secret\""
                    ) {
                        "randomblob(32)".to_owned()
                    } else {
                        "randomblob(600)".to_owned()
                    }
                } else {
                    format!("'{marker}-{i}-' || hex(randomblob(400))")
                };
                (name.clone(), value)
            })
            .unzip();
        let sql = if names.is_empty() {
            format!("INSERT INTO \"{table}\" DEFAULT VALUES")
        } else {
            format!(
                "INSERT OR REPLACE INTO \"{table}\" ({}) VALUES ({})",
                names.join(","),
                values.join(",")
            )
        };
        conn.execute(&sql, [])
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
}

pub(super) fn kind<'a>(overview: &'a LocalDataOverview, id: &str) -> &'a LocalDataKind {
    overview
        .kinds
        .iter()
        .find(|kind| kind.id == id)
        .unwrap_or_else(|| panic!("the list has no kind {id}"))
}

// Fields drop in order: the vault connection closes before the temporary folder is removed, which
// Windows refuses while the file is open.
pub(super) struct Fixture {
    pub(super) paths: VaultPaths,
    pub(super) roots: Roots,
    pub(super) db: Arc<Database>,
    _dir: tempfile::TempDir,
    // Dropped last. The deletion barrier is one per process, so tests that clear the same kind
    // must not overlap.
    _serial: std::sync::MutexGuard<'static, ()>,
}

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(super) fn fixture() -> Fixture {
    let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("dir");
    let paths = VaultPaths::new(dir.path().join("data"));
    let cache = dir.path().join("cache");
    fs::create_dir_all(&cache).expect("cache");
    let db = open_vault(&paths);
    let roots = Roots {
        vaults: paths.clone(),
        app_cache: cache,
        vault: Some(VAULT.to_owned()),
    };
    Fixture {
        paths,
        roots,
        db: Arc::new(db),
        _dir: dir,
        _serial: serial,
    }
}

pub(super) fn write(path: &Path, bytes: usize) {
    fs::create_dir_all(path.parent().expect("parent")).expect("parent folder");
    fs::write(path, vec![7u8; bytes]).expect("write");
}

pub(super) fn list(fixture: &Fixture) -> LocalDataOverview {
    let mut tables = fixture
        .db
        .read(|conn| Ok(table_facts(conn)?))
        .expect("table facts");
    tables.free_in_file_bytes = fixture
        .db
        .with_connection(|conn| Ok(free_in_file(conn)?))
        .expect("free pages");
    let folders = folder_facts(&fixture.roots).expect("folder facts");
    assemble(&tables, &folders)
}

#[test]
fn every_kind_is_listed_with_its_size_and_the_sizes_add_up() {
    let f = fixture();
    let extension_table = format!("{EXTENSION_KEY}__demo__notes_no_sync");
    f.db.with_connection(|conn| {
        insert_row(conn, "wm_sessions_no_sync");
        insert_row(conn, "haex_mcp_agent_log_no_sync");
        insert_row(conn, "storage_tests_no_sync");
        conn.execute_batch(&format!(
            "CREATE TABLE \"{extension_table}\" (id TEXT PRIMARY KEY NOT NULL, body TEXT);\
             INSERT INTO \"{extension_table}\" VALUES ('1', 'x');"
        ))?;
        Ok(())
    })
    .expect("fill the vault");
    write(
        &LocalFolder::VaultLogs
            .path(&f.roots)
            .expect("logs")
            .join("haex.log"),
        100,
    );
    write(
        &LocalFolder::Thumbnails
            .path(&f.roots)
            .expect("thumbs")
            .join("a.webp"),
        40,
    );
    write(
        &LocalFolder::Models
            .path(&f.roots)
            .expect("models")
            .join("m.gguf"),
        5_000,
    );

    let overview = list(&f);

    for id in [
        "window-session",
        "agent-log",
        "storage-tests",
        "diagnostic-log",
        "cache",
        "models",
    ] {
        assert!(
            kind(&overview, id).bytes > 0,
            "{id} holds data, so it has a size"
        );
    }
    let sum: u64 = overview.kinds.iter().map(|kind| kind.bytes).sum();
    assert_eq!(
        sum, overview.total_bytes,
        "the kinds add up to the total (SC-005)"
    );
    assert!(
        overview.vault_file_bytes > 0,
        "the vault file is shown apart"
    );
    assert!(
        overview.kinds.iter().all(|kind| kind.id != "vault-file"),
        "the vault file is not a kind"
    );
    assert!(kind(&overview, "models").bytes >= 5_000);
}

#[test]
fn one_kind_per_extension_that_has_rows_and_it_is_protected() {
    let f = fixture();
    let table = format!("{EXTENSION_KEY}__demo__notes_no_sync");
    f.db.with_connection(|conn| {
        conn.execute_batch(&format!(
            "CREATE TABLE \"{table}\" (id TEXT PRIMARY KEY NOT NULL, body TEXT);\
             INSERT INTO \"{table}\" VALUES ('1', 'x');"
        ))?;
        Ok(())
    })
    .expect("create the extension table");

    let overview = list(&f);

    let extensions: Vec<&LocalDataKind> = overview
        .kinds
        .iter()
        .filter(|kind| kind.id.starts_with("extension-data:"))
        .collect();
    assert_eq!(extensions.len(), 1);
    let extension = extensions[0];
    assert!(extension.extension_id.is_some());
    assert!(extension.bytes > 0);
    assert_eq!(extension.class, Class::Protected);
    assert!(!extension.can_clear, "an extension's kind is protected");
    assert_eq!(extension.scope, Scope::Vault);
}

#[test]
fn can_clear_is_only_for_a_clearable_kind_with_data() {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_row(conn, "haex_mcp_agent_log_no_sync");
        insert_row(conn, "storage_tests_no_sync");
        Ok(())
    })
    .expect("fill");
    write(
        &LocalFolder::Models
            .path(&f.roots)
            .expect("models")
            .join("m.gguf"),
        10,
    );

    let overview = list(&f);

    assert!(
        kind(&overview, "agent-log").can_clear,
        "clearable with rows"
    );
    assert!(
        !kind(&overview, "window-session").can_clear,
        "clearable but empty"
    );
    assert!(
        !kind(&overview, "storage-tests").can_clear,
        "protected, even with rows"
    );
    assert!(kind(&overview, "models").can_clear, "clearable with a file");
    assert!(!kind(&overview, "cache").can_clear, "clearable but no file");
    assert!(
        overview
            .kinds
            .iter()
            .filter(|kind| kind.class == Class::Protected)
            .all(|kind| !kind.can_clear),
        "no protected kind offers deletion"
    );
}

#[test]
fn a_kind_whose_rows_are_deleted_cannot_be_cleared_although_its_pages_remain() {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_row(conn, "haex_mcp_agent_log_no_sync");
        conn.execute("DELETE FROM haex_mcp_agent_log_no_sync", [])?;
        Ok(())
    })
    .expect("fill and empty");

    let overview = list(&f);

    let agent = kind(&overview, "agent-log");
    assert!(agent.bytes > 0, "the table keeps its root page");
    assert!(!agent.can_clear, "but it has no rows to delete");
}

#[test]
fn scope_follows_the_registry() {
    let f = fixture();
    let overview = list(&f);

    for id in [
        "models",
        "cache",
        "pending-attachments",
        "installation",
        "other-files",
    ] {
        assert_eq!(kind(&overview, id).scope, Scope::Shared, "{id}");
    }
    for id in ["diagnostic-log", "agent-log", "storage-tests", "self-test"] {
        assert_eq!(kind(&overview, id).scope, Scope::Vault, "{id}");
    }
}

#[test]
fn a_file_in_a_managed_folder_that_no_variant_names_is_other_files() {
    let f = fixture();
    let before = kind(&list(&f), "other-files").bytes;
    // The tables of the kind take pages of their own, so only the growth is the report file.
    let self_test_before = kind(&list(&f), "self-test").bytes;

    write(
        &f.roots.app_cache.join("unknown-cache-folder").join("blob"),
        300,
    );
    write(
        &f.paths
            .folder(VAULT)
            .join("chat-files")
            .join("received.bin"),
        200,
    );
    write(&f.paths.database(VAULT).with_extension("db.bak"), 75);
    write(&f.paths.root().join("vaults-of-the-phone.json"), 50);
    // These are named by a variant, so they are not other files.
    write(
        &LocalFolder::VaultLogs
            .path(&f.roots)
            .expect("logs")
            .join("haex.log"),
        1_000,
    );
    write(
        &f.paths
            .subfolder(VAULT, SELF_TEST_REPORTS_FOLDER)
            .join("report.json"),
        1_000,
    );

    let overview = list(&f);

    let other = kind(&overview, "other-files");
    assert_eq!(other.bytes - before, 625, "only the four unnamed files");
    assert_eq!(other.class, Class::Protected);
    assert!(!other.can_clear);
    assert_eq!(kind(&overview, "diagnostic-log").bytes, 1_000);
    assert_eq!(kind(&overview, "self-test").bytes - self_test_before, 1_000);
}

// On Windows the cache folder and the app data folder are one directory: every byte under it is
// counted once, and the vault files do not land in other files.
#[test]
fn a_cache_folder_that_is_the_data_folder_counts_each_byte_once() {
    let mut f = fixture();
    f.roots.app_cache = f.paths.root().to_path_buf();
    let before = kind(&list(&f), "other-files").bytes;
    let file = fs::metadata(f.paths.database(VAULT))
        .expect("vault file")
        .len();
    assert!(
        before < file,
        "{before} bytes of other files would include the vault files"
    );

    write(&f.paths.root().join("unknown-folder").join("blob"), 300);
    write(
        &f.paths
            .folder(VAULT)
            .join("chat-files")
            .join("received.bin"),
        200,
    );
    write(&f.paths.database(VAULT).with_extension("db.bak"), 75);
    write(&f.paths.root().join("vaults-of-the-phone.json"), 50);

    let overview = list(&f);

    assert_eq!(
        kind(&overview, "other-files").bytes - before,
        625,
        "each unnamed file once"
    );
    let sum: u64 = overview.kinds.iter().map(|kind| kind.bytes).sum();
    assert_eq!(sum, overview.total_bytes);
}

// The same shared folder reached through a link: the models under it are counted as models only.
#[cfg(unix)]
#[test]
fn a_cache_folder_that_is_a_link_to_the_data_folder_counts_each_byte_once() {
    let mut f = fixture();
    let alias = f._dir.path().join("alias-of-data");
    std::os::unix::fs::symlink(f.paths.root(), &alias).expect("link");
    f.roots.app_cache = alias;
    let before = kind(&list(&f), "other-files").bytes;

    let models = LocalFolder::Models.path(&f.roots).expect("models folder");
    write(&models.join("model.gguf"), 400);

    let overview = list(&f);

    assert_eq!(kind(&overview, "other-files").bytes, before);
    let sum: u64 = overview.kinds.iter().map(|kind| kind.bytes).sum();
    assert_eq!(sum, overview.total_bytes);
}

#[test]
fn the_vault_file_is_shown_apart_and_is_not_other_files() {
    let f = fixture();
    let overview = list(&f);

    let file = fs::metadata(f.paths.database(VAULT))
        .expect("vault file")
        .len();
    assert!(overview.vault_file_bytes >= file);
    let other = kind(&overview, "other-files").bytes;
    assert!(
        other < file,
        "{other} bytes of other files would include the vault file"
    );
}

#[test]
fn free_pages_in_the_file_are_reported_apart() {
    let f = fixture();
    f.db.with_connection(|conn| {
        conn.execute_batch(
            "CREATE TABLE scratch_for_pages (v BLOB);\
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 200) \
             INSERT INTO scratch_for_pages SELECT randomblob(2000) FROM n;\
             DROP TABLE scratch_for_pages;",
        )?;
        Ok(())
    })
    .expect("make free pages");

    let overview = list(&f);

    assert!(
        overview.free_in_file_bytes > 0,
        "dropped pages are free pages"
    );
    let sum: u64 = overview.kinds.iter().map(|kind| kind.bytes).sum();
    assert_eq!(sum, overview.total_bytes);
}
