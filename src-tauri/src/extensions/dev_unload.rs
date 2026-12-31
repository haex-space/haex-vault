use haex_crdt::rusqlite::params;
use haex_crdt::{AuthContext, Authorization, CrdtTransaction, GuardedWriteOptions, SqlGuard};
use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::extensions::dev::{registration, DevRegistration};
use crate::extensions::ids::ExtensionTable;
use crate::extensions::registry::purge::{prefixed, quoted};
use crate::extensions::sql::authorizer::MIGRATION_JOURNAL;
use crate::extensions::sql::migrate::applying;
use crate::locks::lock_or_recover;
use crate::vault_gate::VaultDb;

fn registrations(tx: &mut CrdtTransaction<'_>) -> Result<Vec<DevRegistration>> {
    tx.query_map("SELECT id FROM dev_extensions_no_sync", &[], |row| {
        row.get::<_, String>(0)
    })?
    .into_iter()
    .map(|id| {
        let id = Uuid::parse_str(&id).map_err(|_| HaexError::LocalDataProtected {
            kind_id: "dev-extensions".to_owned(),
        })?;
        registration(tx, id)?.ok_or_else(|| HaexError::LocalDataProtected {
            kind_id: "dev-extensions".to_owned(),
        })
    })
    .collect()
}

fn keeps_protected_data(
    tx: &mut CrdtTransaction<'_>,
    registration: &DevRegistration,
    names: &[String],
) -> Result<bool> {
    for name in names {
        if ExtensionTable::parse(name).is_ok_and(|table| table.prefix == registration.prefix)
            && name.to_ascii_lowercase().ends_with("_no_sync")
            && tx
                .query_row(
                    &format!("SELECT 1 FROM {} LIMIT 1", quoted(name)),
                    &[],
                    |_| Ok(()),
                )?
                .is_some()
        {
            return Ok(true);
        }
    }
    let extension = registration.id.to_string();
    Ok(tx
        .query_row(
            &format!("SELECT 1 FROM {MIGRATION_JOURNAL} WHERE extension_id = ?1 LIMIT 1"),
            params![extension],
            |_| Ok(()),
        )?
        .is_some())
}

fn unload(tx: &mut CrdtTransaction<'_>, registration: &DevRegistration) -> Result<()> {
    for (kind, name) in prefixed(tx, &registration.prefix)? {
        let kind = if kind == "view" { "VIEW" } else { "TABLE" };
        tx.execute(&format!("DROP {kind} IF EXISTS {}", quoted(&name)), &[])?;
    }
    let extension = registration.id.to_string();
    tx.execute(
        &format!("DELETE FROM {MIGRATION_JOURNAL} WHERE extension_id = ?1"),
        params![extension],
    )?;
    tx.execute(
        "DELETE FROM extension_logs_no_sync WHERE extension_id = ?1",
        params![extension],
    )?;
    for table in [
        "dev_extension_permissions_no_sync",
        "dev_extension_kv_no_sync",
        "extension_folder_choices_no_sync",
    ] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE extension_id = ?1"),
            params![extension],
        )?;
    }
    tx.execute(
        "DELETE FROM dev_extensions_no_sync WHERE id = ?1",
        params![extension],
    )?;
    Ok(())
}

pub(crate) fn unload_all_if_no_protected_data(db: &VaultDb) -> Result<Vec<Uuid>> {
    let _applying = lock_or_recover(applying());
    let guard = SqlGuard {
        authorizer: std::sync::Arc::new(|_: &AuthContext<'_>| Authorization::Allow),
        progress: None,
        max_value_bytes: None,
    };
    Ok(db.write_guarded_blocking(
        &guard,
        GuardedWriteOptions {
            schema_mode: true,
            local: true,
        },
        |tx| {
            let registrations = registrations(tx)?;
            let names = tx.query_map(
                "SELECT name FROM sqlite_master WHERE type = 'table'",
                &[],
                |row| row.get::<_, String>(0),
            )?;
            for registration in &registrations {
                if keeps_protected_data(tx, registration, &names)? {
                    return Err(HaexError::LocalDataProtected {
                        kind_id: "dev-extensions".to_owned(),
                    }
                    .into());
                }
            }
            for registration in &registrations {
                unload(tx, registration)?;
            }
            Ok(registrations
                .into_iter()
                .map(|registration| registration.id)
                .collect::<Vec<_>>())
        },
    )?)
}
