//! The two kinds of an extension's device-local data (spec 112 T048, R6, FR-014): what the signed
//! manifest declares safe to delete is clearable, the rest is at own risk, and without a verified
//! declaration everything is at own risk.

// The tests create extension tables and fill them on the raw connection of a migrated vault.
#![allow(clippy::disallowed_methods)]

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::extension_kinds::{self, Declarations};
use super::list_tests::{fixture, kind, Fixture};
use super::overview::{assemble, folder_facts, table_facts_with, LocalDataOverview};
use super::registry::{class_of, kind_of_table, kind_of_table_with};
use super::scan::free_in_file;
use super::{Class, KindId, Scope};
use crate::extensions::ids::{extension_id, ExtensionName, PublicKey};

pub(super) const KEY: &str = "aabbccddeeff00112233445566778899aabbccddeeff00112233445566778899";
pub(super) const OTHER_KEY: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
pub(super) const NAME: &str = "demo";
/// A `localData` block that declares the table `cache_no_sync` safe to delete.
pub(super) const DECLARES_CACHE: &str = r#"{"clearable":["cache_no_sync"]}"#;

/// The id of the extension `NAME` of the publisher `key`.
pub(super) fn id_of(key: &str) -> Uuid {
    extension_id(
        &PublicKey::parse(key).expect("key"),
        &ExtensionName::parse(NAME).expect("name"),
    )
}

/// The full name of the extension table `table` of the publisher `key`.
pub(super) fn table_of(key: &str, table: &str) -> String {
    format!("{key}__{NAME}__{table}")
}

/// Registers the extension of `KEY` in the state `state` with a stored manifest, as an install
/// leaves it; `local_data` is its `localData` block, `None` for a manifest without one.
pub(super) fn install(f: &Fixture, local_data: Option<&str>, state: &str) {
    let local_data =
        local_data.map_or_else(String::new, |block| format!(r#""localData":{block},"#));
    let manifest =
        format!(r#"{{{local_data}"name":"{NAME}","publicKey":"{KEY}","version":"1.0.0"}}"#);
    let extension = id_of(KEY).to_string();
    let state = state.to_owned();
    f.db.write(move |tx| {
        tx.execute(
            "INSERT INTO extensions (id, public_key, name, enabled, state, purge_data, \
             installed_at, updated_at) VALUES (?1, ?2, ?3, 1, ?4, 0, 1, 1)",
            params![extension, KEY, NAME, state],
        )?;
        tx.execute(
            "INSERT INTO extension_bundles (id, extension_id, version, manifest_json, \
             signature_json, retired, added_at) VALUES (?1, ?2, '1.0.0', ?3, x'', 0, 1)",
            params![Uuid::new_v4().to_string(), extension, manifest.into_bytes()],
        )?;
        Ok(())
    })
    .expect("install the extension");
}

/// Creates `table` with one row whose body is `body`.
pub(super) fn create_with_row(f: &Fixture, table: &str, body: &str) {
    f.db.with_connection(|conn| {
        conn.execute_batch(&format!(
            "CREATE TABLE \"{table}\" (id TEXT PRIMARY KEY NOT NULL, body TEXT);"
        ))?;
        conn.execute(&format!("INSERT INTO \"{table}\" VALUES ('1', ?1)"), [body])?;
        Ok(())
    })
    .expect("create the table");
}

/// The list as the page reads it, with the declarations of the installed extensions.
pub(super) fn list_declared(f: &Fixture) -> LocalDataOverview {
    let declarations = extension_kinds::load(&f.db).expect("declarations");
    let mut tables =
        f.db.read(|conn| Ok(table_facts_with(conn, &declarations)?))
            .expect("table facts");
    tables.free_in_file_bytes =
        f.db.with_connection(|conn| Ok(free_in_file(conn)?))
            .expect("free pages");
    assemble(&tables, &folder_facts(&f.roots).expect("folder facts"))
}

#[test]
fn a_declared_table_is_in_the_cache_kind_and_the_rest_at_own_risk() {
    let id = id_of(KEY);
    let mut declarations = Declarations::default();
    declarations.insert(id, ["Cache_No_Sync".to_owned()]);

    assert_eq!(
        kind_of_table_with(&table_of(KEY, "cache_no_sync"), &declarations),
        Some(KindId::extension_cache(id)),
        "the name matches in any case"
    );
    assert_eq!(
        kind_of_table_with(&table_of(KEY, "keys_no_sync"), &declarations),
        Some(KindId::extension_data(id))
    );
    assert_eq!(
        kind_of_table_with(&table_of(OTHER_KEY, "cache_no_sync"), &declarations),
        Some(KindId::extension_data(id_of(OTHER_KEY))),
        "a declaration counts only for its own extension"
    );
    assert_eq!(
        kind_of_table(&table_of(KEY, "cache_no_sync")),
        Some(KindId::extension_data(id)),
        "without declarations every table is at own risk"
    );
}

#[test]
fn a_declared_table_that_syncs_is_never_a_kind() {
    let id = id_of(KEY);
    let mut declarations = Declarations::default();
    declarations.insert(id, ["notes".to_owned()]);
    assert_eq!(
        kind_of_table_with(&table_of(KEY, "notes"), &declarations),
        None,
        "data that syncs is out of scope"
    );
}

#[test]
fn the_cache_kind_is_clearable_and_the_data_kind_at_own_risk() {
    let id = id_of(KEY);
    assert_eq!(
        class_of(&KindId::extension_cache(id)),
        Some(Class::Clearable)
    );
    assert_eq!(
        class_of(&KindId::extension_data(id)),
        Some(Class::AtOwnRisk)
    );
    assert_eq!(KindId::extension_cache(id).extension_id(), Some(id));
    assert!(!KindId::extension_data(id).is_extension_cache());
}

#[test]
fn an_installed_extension_declares_what_its_manifest_lists() {
    let f = fixture();
    install(&f, Some(DECLARES_CACHE), "installed");
    let declarations = extension_kinds::load(&f.db).expect("declarations");
    assert!(declarations.declares(id_of(KEY), "cache_no_sync"));
    assert!(!declarations.declares(id_of(KEY), "keys_no_sync"));
}

#[test]
fn no_block_a_block_of_another_shape_or_a_removed_extension_declares_nothing() {
    for (block, state) in [
        (None, "installed"),
        (Some(r#"{"clearable":"cache_no_sync"}"#), "installed"),
        (Some(r#"["cache_no_sync"]"#), "installed"),
        (Some(DECLARES_CACHE), "removed"),
    ] {
        let f = fixture();
        install(&f, block, state);
        let declarations = extension_kinds::load(&f.db).expect("declarations");
        assert!(
            !declarations.declares(id_of(KEY), "cache_no_sync"),
            "{block:?} {state}"
        );
    }
}

#[test]
fn the_list_shows_both_kinds_of_one_extension_and_each_can_be_deleted() {
    let f = fixture();
    install(&f, Some(DECLARES_CACHE), "installed");
    create_with_row(&f, &table_of(KEY, "cache_no_sync"), "rebuilt when needed");
    create_with_row(&f, &table_of(KEY, "keys_no_sync"), "only on this device");

    let overview = list_declared(&f);

    let id = id_of(KEY);
    let cache = kind(&overview, KindId::extension_cache(id).as_str());
    assert_eq!(cache.class, Class::Clearable);
    assert!(cache.can_clear);
    assert!(cache.bytes > 0);
    assert_eq!(cache.scope, Scope::Vault);
    assert_eq!(cache.extension_id.as_deref(), Some(id.to_string().as_str()));
    let data = kind(&overview, KindId::extension_data(id).as_str());
    assert_eq!(data.class, Class::AtOwnRisk);
    assert!(data.can_clear);
    assert!(data.bytes > 0);
    assert_eq!(data.extension_id.as_deref(), Some(id.to_string().as_str()));
    assert_eq!(
        overview.total_bytes,
        overview.kinds.iter().map(|k| k.bytes).sum::<u64>(),
        "every table is in exactly one kind"
    );
}

#[test]
fn the_e2e_test_extension_installs_starts_and_gives_both_kinds() {
    use std::sync::Arc;

    use crate::extensions::registry::install::install;
    use crate::extensions::registry::start::start;
    use crate::storage::known_devices;
    use crate::vault_gate::VaultGate;

    let f = fixture();
    let vault = VaultGate::new()
        .vault_db(Arc::clone(&f.db))
        .expect("vault handle");
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .expect("devices")[0]
        .vault_device_uuid;
    let bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/extension_e2e/local-data.xt"),
    )
    .expect("the bundle of the e2e scene local-data-extension");
    let extension = install(&vault, &bytes, vec![], false, device, 1)
        .expect("installed")
        .ids
        .extension_id;
    start(&vault, extension, device, 2, None).expect("started, migrations applied");

    let overview = list_declared(&f);

    let cache = kind(&overview, KindId::extension_cache(extension).as_str());
    assert_eq!(cache.class, Class::Clearable);
    assert!(cache.can_clear, "the migration wrote a row: {cache:?}");
    let data = kind(&overview, KindId::extension_data(extension).as_str());
    assert_eq!(data.class, Class::AtOwnRisk);
    assert!(data.can_clear, "the migration wrote a row: {data:?}");
}

#[test]
fn one_kind_per_extension_that_has_rows_and_without_a_declaration_it_is_at_own_risk() {
    let f = fixture();
    let table = table_of(KEY, "notes_no_sync");
    f.db.with_connection(|conn| {
        conn.execute_batch(&format!(
            "CREATE TABLE \"{table}\" (id TEXT PRIMARY KEY NOT NULL, body TEXT);\
             INSERT INTO \"{table}\" VALUES ('1', 'x');"
        ))?;
        Ok(())
    })
    .expect("create the extension table");

    let overview = list_declared(&f);

    let extensions: Vec<_> = overview
        .kinds
        .iter()
        .filter(|kind| kind.extension_id.is_some())
        .collect();
    assert_eq!(extensions.len(), 1, "{extensions:?}");
    let extension = extensions[0];
    assert_eq!(extension.id, KindId::extension_data(id_of(KEY)).as_str());
    assert!(extension.extension_id.is_some());
    assert!(extension.bytes > 0);
    assert_eq!(extension.class, Class::AtOwnRisk);
    assert!(
        extension.can_clear,
        "an extension's undeclared data can be deleted at own risk"
    );
    assert_eq!(extension.scope, Scope::Vault);
}
