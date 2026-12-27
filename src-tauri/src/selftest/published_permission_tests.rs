//! An answer to a permission question leaves the published test vault published (spec 111 FR-004,
//! FR-018): the real question of the test extension, answered with "remember".

use std::sync::{Arc, Mutex};

use haex_crdt::Database;
use serde_json::{json, Value};
use uuid::Uuid;

use super::published::is_published;
use super::vault_builder::build_open;
use crate::extensions::bridge::dispatch::{call, CallContext, Emit};
use crate::extensions::commands::permissions::{keepable, resolve, PermissionResolveArgs};
use crate::extensions::host::ExtensionHost;
use crate::extensions::permissions::prompts::PermissionDecision;
use crate::extensions::registry::effective::effective_bundle;
use crate::storage::known_devices;
use crate::storage::query::Query;
use crate::vault_gate::VaultGate;

#[derive(Default)]
struct Recorded(Mutex<Vec<(String, Value)>>);

impl Emit for Recorded {
    fn emit(&self, event: &str, payload: Value) {
        self.0.lock().unwrap().push((event.to_owned(), payload));
    }
}

/// Asks as the test extension for another extension's table, allows with "remember" through the
/// gate with these two facts, and returns whether the vault still is the published one.
fn published_after_allow(restricted: bool, running: bool) -> bool {
    let dir = tempfile::tempdir().unwrap();
    let (db, _) = build_open(dir.path(), "pw").unwrap();
    let vault = VaultGate::new().vault_db(Arc::<Database>::new(db)).unwrap();
    assert!(vault.read_blocking(|q| is_published(q)).unwrap());

    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .unwrap()[0]
        .vault_device_uuid;
    let extension = vault
        .read_blocking(|q| q.query_row("SELECT id FROM extensions", &[], |r| r.get::<_, String>(0)))
        .unwrap()
        .map(|id| Uuid::parse_str(&id).unwrap())
        .unwrap();
    let bundle_id = vault
        .read_blocking(move |q| effective_bundle(q, extension).map_err(Into::into))
        .unwrap()
        .unwrap()
        .bundle_id;
    let host = Arc::new(ExtensionHost::default());
    let recorded = Arc::new(Recorded::default());
    let ctx = CallContext {
        db: vault.clone(),
        session: host.frames.open(extension, bundle_id, "tab"),
        host,
        device,
        backend_deadline: None,
        emitter: Arc::clone(&recorded) as Arc<dyn Emit>,
    };
    let sql = format!("SELECT * FROM {}__cal__events", "b".repeat(64));
    assert!(call(&ctx, "extension_database_query", &json!({ "sql": sql })).is_err());

    let request_id = recorded
        .0
        .lock()
        .unwrap()
        .iter()
        .find(|(event, _)| event == "extension-permission-request")
        .map(|(_, payload)| payload["requestId"].as_str().unwrap().to_owned())
        .expect("the extension asks");
    let args = PermissionResolveArgs {
        request_id,
        decision: PermissionDecision::Allow,
        remember: true,
        model: None,
    };
    let args = keepable(args, restricted, running);
    resolve(&ctx.db, &ctx.host, &*recorded, device, args, 2).unwrap();
    vault.read_blocking(|q| is_published(q)).unwrap()
}

#[test]
fn an_answer_in_the_published_vault_or_during_a_run_writes_no_row() {
    assert!(published_after_allow(true, false));
    assert!(published_after_allow(false, true));
    // Without the gate the row is written and the vault is another one, which the gate prevents.
    assert!(!published_after_allow(false, false));
}
