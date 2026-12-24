//! Finding the installed extensions that deliver suites to the self-test (spec 111 T046,
//! contracts/test-extension.md): the tool `selftest_run` that only reads, a list of suites in the
//! manifest, enabled and ready on this device.

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::extension_discovery::{find, TestExtension, TABLE};
use crate::extensions::registry::install::install;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::vault_gate::{VaultDb, VaultGate};

const SUITES: &str = r#"{"suites":[{"id":"files","name":"File streams"}]}"#;

struct Vault {
    _dir: tempfile::TempDir,
    db: VaultDb,
    device: Uuid,
}

fn vault() -> Vault {
    let (dir, db) = open_test_vault();
    let db = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let device = db
        .read_blocking(|q| known_devices::list_devices(q))
        .unwrap()[0]
        .vault_device_uuid;
    Vault {
        _dir: dir,
        db,
        device,
    }
}

fn run_tool(name: &str, effect: &str) -> String {
    format!(
        r#"{{"name":"{name}","title":{{"de":"Lauf","en":"Run"}},"description":"Runs a suite.","inputSchema":{{"type":"object"}},"effect":"{effect}","examples":{{"de":["Lauf?"],"en":["Run?"]}}}}"#
    )
}

/// A signed bundle of the extension `name`; `tool` is a manifest tool, `selftest` the block.
fn bundle(name: &str, tool: Option<String>, selftest: Option<&str>) -> Vec<u8> {
    let tools = tool.map_or(String::new(), |t| format!(r#","tools":[{t}]"#));
    let selftest = selftest.map_or(String::new(), |s| format!(r#","selftest":{s}"#));
    let manifest = haex_bundle::jcs::parse_restricted(&format!(
        r#"{{"name":"{name}","version":"1.0.0","displayName":"Self-test {name}","permissions":{{}}{tools}{selftest}}}"#
    ))
    .unwrap();
    let files = vec![haex_bundle::Entry {
        path: "index.html".into(),
        data: b"<!doctype html><title>t</title>".to_vec(),
    }];
    haex_bundle::build_archive(files, manifest, &SigningKey::from_bytes(&[9; 32])).unwrap()
}

impl Vault {
    fn install(&self, bytes: &[u8]) -> Uuid {
        install(&self.db, bytes, vec![], false, self.device, 1_000)
            .unwrap()
            .ids
            .extension_id
    }

    fn found(&self) -> Vec<TestExtension> {
        let device = self.device;
        self.db
            .read_blocking(move |q| find(q, device).map_err(Into::into))
            .unwrap()
    }

    fn set(&self, sql: &'static str, id: Uuid) {
        self.db
            .write_blocking(move |tx| tx.execute(sql, params![id.to_string()]).map(drop))
            .unwrap();
    }
}

#[test]
fn an_extension_with_the_tool_and_a_list_of_suites_is_found() {
    let v = vault();
    let id = v.install(&bundle(
        "selftest",
        Some(run_tool("selftest_run", "read")),
        Some(SUITES),
    ));

    let found = v.found();

    assert_eq!(found.len(), 1);
    let ext = &found[0];
    assert_eq!(ext.id, id);
    assert_eq!(ext.name, "selftest");
    assert_eq!(ext.title, "Self-test selftest");
    assert_eq!(
        ext.suites.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        ["files"]
    );
    assert_eq!(ext.def.extension_id, id);
    assert_eq!(ext.def.tool.name, "selftest_run");
}

#[test]
fn the_table_of_the_results_carries_the_prefix_of_the_extension() {
    let v = vault();
    v.install(&bundle(
        "selftest",
        Some(run_tool("selftest_run", "read")),
        Some(SUITES),
    ));

    let ext = &v.found()[0];

    assert!(
        ext.table.ends_with(&format!("__selftest__{TABLE}")),
        "{}",
        ext.table
    );
    assert!(ext.table.starts_with(ext.public_key.as_str()));
}

#[test]
fn an_extension_without_the_tool_or_without_suites_is_not_found() {
    let v = vault();
    v.install(&bundle("no-tool", None, Some(SUITES)));
    v.install(&bundle(
        "no-suites",
        Some(run_tool("selftest_run", "read")),
        None,
    ));
    v.install(&bundle(
        "other-tool",
        Some(run_tool("selftest_other", "read")),
        Some(SUITES),
    ));

    assert!(v.found().is_empty());
}

#[test]
fn a_tool_that_does_more_than_read_is_not_run() {
    let v = vault();
    v.install(&bundle(
        "changer",
        Some(run_tool("selftest_run", "change")),
        Some(SUITES),
    ));
    v.install(&bundle(
        "destroyer",
        Some(run_tool("selftest_run", "destructive")),
        Some(SUITES),
    ));

    assert!(v.found().is_empty());
}

#[test]
fn an_extension_that_is_switched_off_or_not_installed_is_not_found() {
    let v = vault();
    let off = v.install(&bundle(
        "off",
        Some(run_tool("selftest_run", "read")),
        Some(SUITES),
    ));
    let gone = v.install(&bundle(
        "gone",
        Some(run_tool("selftest_run", "read")),
        Some(SUITES),
    ));
    v.set("UPDATE extensions SET enabled = 0 WHERE id = ?1", off);
    v.set(
        "UPDATE extensions SET state = 'removed' WHERE id = ?1",
        gone,
    );

    assert!(v.found().is_empty());
}

#[test]
fn an_extension_that_is_not_ready_on_this_device_is_not_found() {
    let v = vault();
    let id = v.install(&bundle(
        "waiting",
        Some(run_tool("selftest_run", "read")),
        Some(SUITES),
    ));
    let device = v.device.to_string();
    v.db.write_blocking(move |tx| {
        tx.execute(
            "DELETE FROM extension_device_status WHERE extension_id = ?1",
            params![id.to_string()],
        )?;
        tx.execute(
            "INSERT INTO extension_device_status \
                 (id, extension_id, vault_device_uuid, status, updated_at) \
                 VALUES (?1, ?2, ?3, 'incompatible', 1)",
            params![Uuid::new_v4().to_string(), id.to_string(), device],
        )
        .map(drop)
    })
    .unwrap();

    assert!(v.found().is_empty());
}
