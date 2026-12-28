#![allow(clippy::disallowed_methods)]

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::DevExtensionsOwner;
use crate::error::HaexError;
use crate::extensions::host::ExtensionHost;
use crate::local_data::owner::Owner;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::storage::query::Query;
use crate::vault_gate::{VaultDb, VaultGate};

const KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

struct Setup {
    _dir: tempfile::TempDir,
    vault: VaultDb,
    device: Uuid,
}

fn setup() -> Setup {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).expect("vault db");
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .expect("devices")[0]
        .vault_device_uuid;
    Setup {
        _dir: dir,
        vault,
        device,
    }
}

impl Setup {
    fn owner(&self) -> DevExtensionsOwner {
        DevExtensionsOwner::new(
            self.vault.clone(),
            Arc::new(ExtensionHost::default()),
            self.device,
            Arc::new(|_| {}),
        )
    }

    fn register(&self, id: Uuid) {
        let id = id.to_string();
        let device = self.device.to_string();
        self.vault
            .write_blocking(move |tx| {
                tx.execute(
                    "INSERT INTO dev_extensions_no_sync \
                     (id, public_key, name, display_name, enabled, vault_device_uuid, project_path, \
                     dev_url, installed_at, updated_at) \
                     VALUES (?1, ?2, 'demo', 'Demo', 1, ?3, '/tmp/demo', \
                     'http://localhost:5199', 0, 0)",
                    params![id, KEY, device],
                )
                .map(drop)
            })
            .expect("register the development version");
    }

    fn sql(&self, sql: &str) {
        let sql = sql.to_owned();
        self.vault
            .write_blocking(move |tx| tx.execute(&sql, &[]).map(drop))
            .expect("sql");
    }

    fn count(&self, sql: &str) -> i64 {
        let sql = sql.to_owned();
        self.vault
            .read_blocking(move |q| q.query_row(&sql, &[], |r| r.get::<_, i64>(0)))
            .expect("count")
            .unwrap_or(0)
    }

    fn rows(&self, table: &str) -> String {
        let sql = format!(
            "SELECT COALESCE(group_concat(quote(id) || ',' || quote(body), '|'), '') \
             FROM \"{table}\""
        );
        self.vault
            .read_blocking(move |q| q.query_row(&sql, &[], |r| r.get::<_, String>(0)))
            .expect("rows")
            .unwrap_or_default()
    }
}

#[test]
fn a_development_version_that_keeps_protected_data_is_refused_and_keeps_it() {
    let setup = setup();
    let id = Uuid::new_v4();
    setup.register(id);
    let table = format!("{KEY}__demo__notes_no_sync");
    setup.sql(&format!(
        "CREATE TABLE \"{table}\" (id TEXT PRIMARY KEY, body TEXT)"
    ));
    setup.sql(&format!("INSERT INTO \"{table}\" VALUES ('1', 'kept')"));
    let before = setup.rows(&table);
    assert!(!before.is_empty());

    let result = setup.owner().before();

    assert!(
        matches!(&result, Err(HaexError::LocalDataProtected { kind_id })
            if kind_id == "dev-extensions"),
        "{result:?}"
    );
    assert_eq!(setup.rows(&table), before, "the protected rows stay");
    assert_eq!(
        setup.count("SELECT COUNT(*) FROM dev_extensions_no_sync"),
        1,
        "nothing was unloaded"
    );
}

#[test]
fn a_development_version_with_a_migration_journal_row_is_refused() {
    let setup = setup();
    let id = Uuid::new_v4();
    setup.register(id);
    let id = id.to_string();
    setup.sql(&format!(
        "INSERT INTO extension_migrations_applied_no_sync \
         (extension_id, name, sql_sha256, applied_at) \
         VALUES ('{id}', 'one', 'hash', 0)"
    ));

    let result = setup.owner().before();

    assert!(
        matches!(&result, Err(HaexError::LocalDataProtected { kind_id })
            if kind_id == "dev-extensions"),
        "{result:?}"
    );
    assert_eq!(
        setup.count(&format!(
            "SELECT COUNT(*) FROM extension_migrations_applied_no_sync WHERE extension_id = '{id}'"
        )),
        1,
        "the protected migration record stays"
    );
}

#[test]
fn a_development_version_without_protected_data_is_unloaded() {
    let setup = setup();
    setup.register(Uuid::new_v4());

    setup.owner().before().expect("unload");

    assert_eq!(
        setup.count("SELECT COUNT(*) FROM dev_extensions_no_sync"),
        0,
        "the registration is gone"
    );
}

#[test]
fn a_backend_call_has_ended_before_anything_is_deleted() {
    let setup = setup();
    let id = Uuid::new_v4();
    setup.register(id);
    let owner = setup.owner();
    let bound = Duration::from_secs(20);
    // Stands for a running call: inside the gate until dropped.
    let running = owner
        .host
        .backend_gate
        .enter(id, Instant::now() + bound, 1, 1)
        .expect("enter");
    std::thread::scope(|scope| {
        let cleared = scope.spawn(|| owner.before());
        let start = Instant::now();
        while !running.cancel().load(Ordering::Acquire) {
            assert!(start.elapsed() < bound, "the call was not cancelled");
            std::thread::sleep(Duration::from_millis(5));
        }
        let kept = setup.count("SELECT COUNT(*) FROM dev_extensions_no_sync");
        drop(running);
        cleared.join().expect("thread").expect("unload");
        assert_eq!(kept, 1, "nothing is deleted while the call runs");
    });
    assert_eq!(
        setup.count("SELECT COUNT(*) FROM dev_extensions_no_sync"),
        0
    );
}
