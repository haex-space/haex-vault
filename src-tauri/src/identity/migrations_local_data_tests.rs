//! The guarantee of spec 112 FR-007 and SC-001: every table that stays on the device belongs to a kind.
//!
//! The test opens a fully migrated vault, takes every table whose name ends in `_no_sync`, and fails,
//! naming the table, when the registry has no line for it. It also fails for a registry line whose
//! table no migration creates (a rename left a stale line), for a line that names no kind, and for a
//! kind without a source or without its texts in both locale files. A migration that adds a table
//! therefore cannot be merged without saying what the table is and whether a person may clear it.

// The test reads the schema of the vault directly.
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeSet;

use serde_json::Value;

use super::migrations_tests::open;
use crate::identity::haex_migration_source;
use crate::local_data::folders::LocalFolder;
use crate::local_data::registry::{kind_def, kind_of_table, KINDS, NO_SYNC_SUFFIX, TABLES};
use crate::local_data::Class;

const EN: &str = include_str!("../../../src/i18n/locales/en.json");
const DE: &str = include_str!("../../../src/i18n/locales/de.json");

/// The two tables of the old park system (spec 118): the migrations still create them, because a
/// vault written by an older version carries rows in them that `sync::legacy_park_import` reads
/// and drops right after the vault opens, so they never stay on a device and have no kind.
const LEGACY_PARK_TABLES: [&str; 2] = ["sync_parked_groups_no_sync", "sync_progress_no_sync"];

/// The names of the tables of a fresh, fully migrated vault.
fn tables_of_a_migrated_vault() -> BTreeSet<String> {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(
        dir.path(),
        "local-data-classification",
        true,
        haex_migration_source(),
    );
    db.with_connection(|conn| {
        let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
        let names = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<BTreeSet<_>, _>>()?;
        Ok(names)
    })
    .expect("read sqlite_master")
}

#[tokio::test]
async fn every_device_local_table_of_a_migrated_vault_has_a_kind() {
    let tables = tokio::task::spawn_blocking(tables_of_a_migrated_vault)
        .await
        .expect("join");
    let without_kind: Vec<&String> = tables
        .iter()
        .filter(|name| name.to_ascii_lowercase().ends_with(NO_SYNC_SUFFIX))
        .filter(|name| kind_of_table(name).is_none())
        .filter(|name| !LEGACY_PARK_TABLES.contains(&name.as_str()))
        .collect();
    assert!(
        without_kind.is_empty(),
        "these tables stay on the device but belong to no kind: {without_kind:?}. Add each to \
         `TABLES` in `src-tauri/src/local_data/registry.rs` with the kind it belongs to, and say there \
         whether a person may clear it (default: protected)"
    );
}

#[tokio::test]
async fn no_line_of_the_registry_names_a_table_that_does_not_exist() {
    let tables = tokio::task::spawn_blocking(tables_of_a_migrated_vault)
        .await
        .expect("join");
    let stale: Vec<&str> = TABLES
        .iter()
        .map(|(table, _)| *table)
        .filter(|table| !tables.contains(*table))
        .collect();
    assert!(
        stale.is_empty(),
        "these lines of `TABLES` in `src-tauri/src/local_data/registry.rs` name no table of a migrated \
         vault (renamed or dropped?): {stale:?}"
    );
}

#[test]
fn every_line_of_the_registry_names_a_kind_and_no_table_is_listed_twice() {
    let mut seen = BTreeSet::new();
    for (table, kind) in TABLES {
        assert!(
            kind_def(kind).is_some(),
            "{table} names the unknown kind {kind}"
        );
        assert!(
            table.ends_with(NO_SYNC_SUFFIX),
            "{table} does not end in {NO_SYNC_SUFFIX}"
        );
        assert!(seen.insert(*table), "{table} is listed twice");
    }
    let ids: BTreeSet<_> = KINDS.iter().map(|def| def.id).collect();
    assert_eq!(ids.len(), KINDS.len(), "a kind is defined twice");
}

#[test]
fn every_kind_has_a_source() {
    let table_kinds: BTreeSet<&str> = TABLES.iter().map(|(_, kind)| *kind).collect();
    let folder_kinds: BTreeSet<&str> = LocalFolder::ALL.iter().map(|f| f.kind_id()).collect();
    for def in KINDS {
        // "other files" is the remainder of the managed folders and has no source of its own.
        if def.id == "other-files" {
            continue;
        }
        assert!(
            table_kinds.contains(def.id) || folder_kinds.contains(def.id),
            "{} has neither a table nor a folder",
            def.id
        );
    }
}

fn texts(json: &str) -> Value {
    let all: Value = serde_json::from_str(json).expect("a locale file");
    all["settings"]["localData"]["kinds"].clone()
}

#[test]
fn every_kind_has_its_texts_in_both_languages() {
    for (language, json) in [("en", EN), ("de", DE)] {
        let kinds = texts(json);
        for def in KINDS {
            let kind = &kinds[def.id];
            let why = match def.class {
                Class::Clearable => "loss",
                // Only extensions' kinds are at own risk; their texts are shared, not per kind.
                Class::AtOwnRisk => "warning",
                Class::Protected => "reason",
            };
            for key in ["name", "purpose", why] {
                assert!(
                    kind[key].as_str().is_some_and(|text| !text.is_empty()),
                    "settings.localData.kinds.{}.{key} is missing in {language}.json",
                    def.id
                );
            }
        }
    }
}
