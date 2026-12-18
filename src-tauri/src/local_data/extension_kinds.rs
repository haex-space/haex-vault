//! The two kinds of an extension's device-local data (spec 112 R6, FR-014, FR-015).
//!
//! An extension's signed manifest may list, in `localData.clearable`, the `_no_sync` tables its
//! author declares safe to delete; they form the clearable kind `extension-cache:<id>`. Every other
//! `_no_sync` table of the extension forms `extension-data:<id>`, deletable only at the person's own
//! risk. The declaration is read from the manifest of the effective bundle, which was verified when
//! it was installed and is verified again here, as the backend does when it loads the bundle: the
//! bundle rows also arrive by sync, so a row whose signature, key or ids do not hold declares
//! nothing (FR-014). An extension that is not installed (removed with its data kept) or whose
//! manifest cannot be read declares nothing either.

use std::collections::{HashMap, HashSet};

use haex_crdt::Database;
use uuid::Uuid;

use crate::error::Result;
use crate::extensions::backend::source::signed_manifest;
use crate::extensions::ids::{extension_id, ExtensionName, PublicKey};
use crate::extensions::registry::effective::effective_bundle;
use crate::storage::query::{self, Query};

/// Which device-local tables each extension declares safe to delete, by the extension's own name
/// for the table (lower case, without the prefix).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Declarations(HashMap<Uuid, HashSet<String>>);

impl Declarations {
    /// Records the tables `extension` declares; an empty list declares nothing.
    pub fn insert(&mut self, extension: Uuid, tables: impl IntoIterator<Item = String>) {
        let tables: HashSet<String> = tables
            .into_iter()
            .map(|table| table.to_ascii_lowercase())
            .collect();
        if !tables.is_empty() {
            self.0.entry(extension).or_default().extend(tables);
        }
    }

    /// Whether `extension` declares its table `table` (its own name, any case) safe to delete.
    pub fn declares(&self, extension: Uuid, table: &str) -> bool {
        self.0
            .get(&extension)
            .is_some_and(|tables| tables.contains(&table.to_ascii_lowercase()))
    }
}

/// The declarations of every installed extension, from the manifest of its effective bundle.
pub fn read(q: &mut impl Query) -> Result<Declarations> {
    let installed = q.query_map(
        "SELECT id FROM extensions WHERE state = 'installed'",
        &[],
        |row| row.get::<_, String>(0),
    )?;
    let mut declarations = Declarations::default();
    for id in installed {
        let Ok(extension) = Uuid::parse_str(&id) else {
            continue;
        };
        let Some(effective) = effective_bundle(q, extension)? else {
            continue;
        };
        let Some((_, manifest)) = signed_manifest(q, effective.bundle_id)? else {
            continue;
        };
        // The signed manifest must belong to this extension, not to another that a row names.
        if extension_id(&manifest.public_key, &manifest.name) == extension {
            declarations.insert(extension, manifest.local_data_clearable);
        }
    }
    Ok(declarations)
}

/// [`read`] on the read-only view of the vault.
pub fn load(db: &Database) -> Result<Declarations> {
    let mut found = None;
    query::read(db, |q| {
        found = Some(read(q));
        Ok(())
    })?;
    found.unwrap_or_else(|| Ok(Declarations::default()))
}

/// Whether a development version of `extension` is registered on this vault file. Its tables carry the
/// same prefix as the installed extension's, but it runs under an id of its own (per device), so a
/// deletion that stops the installed extension's id would not stop it.
pub fn dev_version_loaded(db: &Database, extension: Uuid) -> Result<bool> {
    let mut loaded = false;
    query::read(db, |q| {
        let rows: Vec<(String, String)> = q.query_map(
            "SELECT public_key, name FROM dev_extensions_no_sync",
            &[],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        loaded = rows.into_iter().any(|(key, name)| {
            match (
                PublicKey::parse_case_insensitive(&key),
                ExtensionName::parse(&name),
            ) {
                (Ok(key), Ok(name)) => extension_id(&key, &name) == extension,
                _ => false,
            }
        });
        Ok(())
    })?;
    Ok(loaded)
}
