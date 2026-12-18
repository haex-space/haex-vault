//! The list of the data that stays on this device (spec 112, contract `local_data_list`, R8).
//!
//! Three steps keep the pieces apart: [`table_facts`] reads the vault (one short read), [`folder_facts`]
//! walks the folders (a blocking task, never inside the read), and [`assemble`] puts both into the list.
//! Every byte is in exactly one kind, or in the remainder **other files**, so the sizes add up to the
//! total (SC-005).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Runtime};
use ts_rs::TS;

use super::extension_kinds::{self, Declarations};
use super::folders::{LocalFolder, Roots};
use super::registry::{class_of, kind_def, kind_of_table_with, KINDS, NO_SYNC_SUFFIX};
use super::scan::{children_bytes, folder_bytes, free_in_file, table_bytes, table_has_data, Read};
use super::{Class, KindId, Scope};
use crate::error::{HaexError, Result};
use crate::instances::vault_paths::DATABASE_FILE;
use crate::vault_gate::VaultDb;

/// The kind of everything that lies in a managed folder and that no variant names.
const OTHER_FILES: &str = "other-files";

/// One kind of device-local data as the page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct LocalDataKind {
    /// Stable id; built-in ids are the keys of the texts.
    pub id: String,
    #[ts(type = "import(\"./LocalDataScope.js\").LocalDataScope")]
    pub scope: Scope,
    #[ts(type = "import(\"./LocalDataClass.js\").LocalDataClass")]
    pub class: Class,
    /// Allocated bytes now.
    #[ts(type = "number")]
    pub bytes: u64,
    /// The kind is clearable or at own risk, and rows or non-empty files exist. Independent of
    /// `bytes`: SQLite keeps the pages of a table after its last row is gone.
    pub can_clear: bool,
    /// The owner says it is in use. Nothing reports that yet, so it is always `false` for now.
    pub busy: bool,
    /// Only for the kinds of one extension.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub extension_id: Option<String>,
}

/// What the page shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct LocalDataOverview {
    /// The sum of `kinds.bytes`, other files included. Not the size of the vault file.
    #[ts(type = "number")]
    pub total_bytes: u64,
    /// The vault file and its SQLite sidecars, shown apart and not part of the total.
    #[ts(type = "number")]
    pub vault_file_bytes: u64,
    /// Free pages inside the vault file: what a compaction gives back.
    #[ts(type = "number")]
    pub free_in_file_bytes: u64,
    #[ts(type = "Array<import(\"./LocalDataKind.js\").LocalDataKind>")]
    pub kinds: Vec<LocalDataKind>,
}

/// The size and presence of what one kind holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    pub bytes: u64,
    pub has_data: bool,
}

impl Facts {
    fn add(&mut self, other: Self) {
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.has_data |= other.has_data;
    }
}

/// What the vault says: the device-local tables by kind.
#[derive(Debug, Default)]
pub struct TableFacts {
    pub kinds: BTreeMap<KindId, Facts>,
    /// Tables that stay on the device but belong to no kind. The classification test makes this empty
    /// for a vault of this build; a newer vault opened by an older build can have some.
    pub unclassified_bytes: u64,
    /// Filled by the caller: the read-only view of the vault refuses the pragmas it needs.
    pub free_in_file_bytes: u64,
}

/// What the folders say.
#[derive(Debug, Default)]
pub struct FolderFacts {
    pub kinds: BTreeMap<KindId, Facts>,
    pub other_bytes: u64,
    pub vault_file_bytes: u64,
}

/// Reads the device-local tables of the vault as if no extension declared a table safe to delete. See
/// [`table_facts_with`].
pub fn table_facts(conn: &impl Read) -> haex_crdt::rusqlite::Result<TableFacts> {
    table_facts_with(conn, &Declarations::default())
}

/// Reads the device-local tables of the vault: the size and presence of each kind. A kind of an
/// extension appears when the extension has a device-local table in it; `declarations` decides which
/// of its two kinds that is (spec 112 R6).
pub fn table_facts_with(
    conn: &impl Read,
    declarations: &Declarations,
) -> haex_crdt::rusqlite::Result<TableFacts> {
    let names = conn.names("SELECT name FROM sqlite_master WHERE type = 'table'")?;
    let mut by_kind: BTreeMap<KindId, Vec<String>> = BTreeMap::new();
    let mut unclassified = Vec::new();
    for name in names {
        if !name.to_ascii_lowercase().ends_with(NO_SYNC_SUFFIX) {
            continue;
        }
        match kind_of_table_with(&name, declarations) {
            Some(kind) => by_kind.entry(kind).or_default().push(name),
            None => unclassified.push(name),
        }
    }

    let mut facts = TableFacts::default();
    for (kind, tables) in by_kind {
        let names: Vec<&str> = tables.iter().map(String::as_str).collect();
        let bytes = table_bytes(conn, &names)?;
        let mut has_data = false;
        for table in &names {
            if table_has_data(conn, table)? {
                has_data = true;
                break;
            }
        }
        facts.kinds.insert(kind, Facts { bytes, has_data });
    }
    let names: Vec<&str> = unclassified.iter().map(String::as_str).collect();
    facts.unclassified_bytes = table_bytes(conn, &names)?;
    Ok(facts)
}

/// Walks the folders: the size and presence of each kind's folders, the remainder in the managed
/// folders, and the size of the vault file. The managed folders are the cache folder, the folder of the
/// open vault, and the files (not the folders) at the top of the app data folder; what no variant of
/// [`LocalFolder`] names there is **other files**.
pub fn folder_facts(roots: &Roots) -> std::io::Result<FolderFacts> {
    // On Windows the cache folder and the app data folder are one directory. Then the walk of the
    // cache folder already reaches the files at the top of the data folder, so the top-level pass
    // below is skipped, and it must not enter `vaults/`, which only the open vault's pass reads.
    // The shared folder is spelled one way, so the named folders match the paths the walk meets.
    let one_root = same_dir(&roots.app_cache, roots.vaults.root());
    let spelled_once;
    let roots = if one_root && roots.app_cache != roots.vaults.root() {
        spelled_once = Roots {
            app_cache: roots.vaults.root().to_path_buf(),
            ..roots.clone()
        };
        &spelled_once
    } else {
        roots
    };
    let mut facts = FolderFacts::default();
    let mut named: HashSet<PathBuf> = HashSet::new();
    for folder in LocalFolder::ALL {
        let Some(path) = folder.path(roots) else {
            continue;
        };
        // One walk: a folder has data when any of its files is not empty, i.e. when its bytes are not 0.
        let bytes = folder_bytes(&path)?;
        let found = Facts {
            bytes,
            has_data: bytes > 0,
        };
        facts.kinds.entry(folder.kind()).or_default().add(found);
        named.insert(path);
    }

    let not_named = |path: &Path, _is_dir: bool| !named.contains(path);
    let vaults_dir = roots.vaults.vaults_dir();
    let cache_not_named = |path: &Path, is_dir: bool| {
        not_named(path, is_dir) && !(one_root && same_dir(path, &vaults_dir))
    };
    facts.other_bytes = children_bytes(&roots.app_cache, &cache_not_named)?;
    if let Some(vault) = roots.vault.as_deref() {
        let database_name = DATABASE_FILE;
        let beside_the_database = |path: &Path, is_dir: bool| {
            let is_database = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name == database_name
                        || name
                            .strip_prefix(database_name)
                            .is_some_and(|suffix| matches!(suffix, "-wal" | "-shm"))
                });
            !is_database && not_named(path, is_dir)
        };
        facts.other_bytes = facts.other_bytes.saturating_add(children_bytes(
            &roots.vaults.folder(vault),
            &beside_the_database,
        )?);

        let database = roots.vaults.database(vault);
        let mut wal = database.clone().into_os_string();
        wal.push("-wal");
        let mut shm = database.clone().into_os_string();
        shm.push("-shm");
        facts.vault_file_bytes = folder_bytes(&database)?
            .saturating_add(folder_bytes(Path::new(&wal))?)
            .saturating_add(folder_bytes(Path::new(&shm))?);
    }
    if !one_root {
        let top_level_files = |path: &Path, is_dir: bool| !is_dir && not_named(path, is_dir);
        facts.other_bytes = facts
            .other_bytes
            .saturating_add(children_bytes(roots.vaults.root(), &top_level_files)?);
    }
    Ok(facts)
}

/// Whether two paths name the same directory: equal as written, or the same after links are resolved.
fn same_dir(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (a.canonicalize(), b.canonicalize()),
            (Ok(a), Ok(b)) if a == b
        )
}

/// Puts the two readings into the list: every kind of the app (also the empty ones), then the kinds of
/// the extensions, then other files.
pub fn assemble(tables: &TableFacts, folders: &FolderFacts) -> LocalDataOverview {
    let facts_of = |kind: &KindId| {
        let mut facts = tables.kinds.get(kind).copied().unwrap_or_default();
        if let Some(found) = folders.kinds.get(kind) {
            facts.add(*found);
        }
        facts
    };
    let entry = |kind: &KindId, scope: Scope, class: Class, facts: Facts| LocalDataKind {
        id: kind.to_string(),
        scope,
        class,
        bytes: facts.bytes,
        can_clear: matches!(class, Class::Clearable | Class::AtOwnRisk) && facts.has_data,
        busy: false,
        extension_id: kind.extension_id().map(|id| id.to_string()),
    };

    let mut kinds: Vec<LocalDataKind> = KINDS
        .iter()
        .filter(|def| def.id != OTHER_FILES)
        .map(|def| {
            let kind = KindId::new(def.id);
            entry(&kind, def.scope, def.class, facts_of(&kind))
        })
        .collect();
    for kind in tables
        .kinds
        .keys()
        .filter(|kind| kind.extension_id().is_some())
    {
        let class = class_of(kind).unwrap_or(Class::Protected);
        kinds.push(entry(kind, Scope::Vault, class, facts_of(kind)));
    }
    if let Some(def) = kind_def(OTHER_FILES) {
        let other = Facts {
            bytes: folders
                .other_bytes
                .saturating_add(tables.unclassified_bytes),
            has_data: false,
        };
        kinds.push(entry(&KindId::new(def.id), def.scope, def.class, other));
    }

    LocalDataOverview {
        total_bytes: kinds
            .iter()
            .fold(0u64, |sum, kind| sum.saturating_add(kind.bytes)),
        vault_file_bytes: folders.vault_file_bytes,
        free_in_file_bytes: tables.free_in_file_bytes,
        kinds,
    }
}

/// The list for the open vault `vault`. The tables are read in one short read; the folders are walked
/// in a blocking task after it, so a large folder never holds the vault's reader.
pub async fn overview<R: Runtime>(
    app: &AppHandle<R>,
    db: &VaultDb,
    vault: &str,
) -> Result<LocalDataOverview> {
    let roots = Roots::from_app(app, Some(vault))?;
    // The clone keeps the vault open while the read runs.
    let db = db.clone();
    let tables = tauri::async_runtime::spawn_blocking(move || {
        let declarations = extension_kinds::load(&db.database())?;
        let mut tables = db
            .database()
            .read(|conn| Ok(table_facts_with(conn, &declarations)?))?;
        tables.free_in_file_bytes = free_pages(&db)?;
        Ok::<_, HaexError>(tables)
    })
    .await
    .map_err(|error| HaexError::PathResolution {
        reason: format!("local data read join: {error}"),
    })??;
    let folders = tauri::async_runtime::spawn_blocking(move || folder_facts(&roots))
        .await
        .map_err(|error| HaexError::PathResolution {
            reason: format!("local data walk join: {error}"),
        })?
        .map_err(|error| HaexError::PathResolution {
            reason: format!("local data walk: {error}"),
        })?;
    Ok(assemble(&tables, &folders))
}

/// The bytes of the free pages in the vault file. `PRAGMA freelist_count` is not allowed on the
/// read-only view, so this reads it on the connection, like the maintenance of the vault does. The
/// statement only reads.
#[allow(clippy::disallowed_methods)]
fn free_pages(db: &VaultDb) -> Result<u64> {
    Ok(db.with_connection(|conn| Ok(free_in_file(conn)?))?)
}
