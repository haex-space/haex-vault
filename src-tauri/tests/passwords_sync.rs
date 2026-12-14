//! The password manager across devices (spec 034, US8, T089): two real replicas exchange their
//! changes through the pull of spec 024 (`sync::outbound`, `sync::inbound`, as `sync_three_devices`
//! does), each with a `PasswordsService` on its own vault. What an entry's columns merge, what a tag
//! is when two devices make it, what a delete with children leaves behind, and that a big
//! attachment arrives whole.

// These tests read raw vault state (rows, markers) that the CRDT write path does not expose.
#![allow(clippy::disallowed_methods)]

#[path = "common/chosen_files.rs"]
mod chosen_files;

#[path = "common/test_signers.rs"]
mod test_signers;

use chosen_files::{chosen, Paths};

use std::sync::Arc;

use haex_crdt::rusqlite::params;
use haex_crdt::Database;

use haex_lib::passwords::access::Caller;
use haex_lib::passwords::model::{
    ItemInput, ItemPatch, KeyValueInput, Patch, SecretField, Target, TargetKind,
};
use haex_lib::passwords::pass::model::PassInput;
use haex_lib::passwords::service::PasswordsService;
use haex_lib::passwords::{tags, ATTACHMENT_LIMIT_BYTES};
use haex_lib::sync::inbound::Inbox;
use haex_lib::sync::outbound::serve_pull_with_budget;
use haex_lib::sync::replica::Replica;
use haex_lib::vault_gate::VaultGate;

#[path = "passwords_sync/attachments_and_deletes.rs"]
mod attachments_and_deletes;
#[path = "passwords_sync/merging.rs"]
mod merging;
#[path = "passwords_sync/references_and_passes.rs"]
mod references_and_passes;

const MARKER: &str = "SECRET-MARKER-SYNC";
/// Pages of 8 MiB, so a 25 MiB attachment travels as one oversized page (a group never splits).
const BUDGET: usize = 8 * 1024 * 1024;

struct Dev {
    _dir: tempfile::TempDir,
    replica: Replica,
    service: PasswordsService,
}

impl Dev {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let config =
            test_signers::trusting_vault_config(&uuid::Uuid::new_v4().to_string(), dir.path());
        let db = Arc::new(Database::open(config).expect("open vault"));
        let vault_db = VaultGate::new()
            .vault_db(Arc::clone(&db))
            .expect("open the gate");
        Self {
            _dir: dir,
            replica: Replica::new(db),
            service: PasswordsService::new(vault_db),
        }
    }

    fn db(&self) -> &Database {
        self.replica.db()
    }

    fn count(&self, sql: &str) -> i64 {
        self.db()
            .with_connection(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
            .expect("count")
    }

    fn markers(&self, table: &str) -> i64 {
        self.count(&format!(
            "SELECT COUNT(*) FROM haex_deleted_rows WHERE table_name = '{table}' \
             AND haex_hlc_no_sync IS NOT NULL"
        ))
    }
}

/// What `to` pulls from `from`, whole.
fn pull(from: &Dev, to: &Dev) {
    let theirs = to.replica.progress().expect("progress");
    let mut outbox = serve_pull_with_budget(&from.replica, &theirs, BUDGET).expect("serve");
    let mut inbox = Inbox::new();
    while let Some(page) = outbox.next_page() {
        inbox.receive(&to.replica, page).expect("receive a page");
    }
}

/// Both directions, twice, so everything has settled.
fn settle(a: &Dev, b: &Dev) {
    for _ in 0..2 {
        pull(a, b);
        pull(b, a);
    }
}

async fn create(dev: &Dev, input: ItemInput) -> String {
    dev.service
        .create_item(&Caller::User, &[], input, None)
        .await
        .expect("create")
}

fn full_item(title: &str, tags: &[&str]) -> ItemInput {
    ItemInput {
        title: Some(title.to_string()),
        username: Some("alice".to_string()),
        password: Some(format!("{MARKER}-pw")),
        tags: tags.iter().map(|t| t.to_string()).collect(),
        key_values: vec![KeyValueInput {
            key: "PIN".to_string(),
            value: Some(format!("{MARKER}-pin")),
        }],
        ..ItemInput::default()
    }
}

async fn password_of(dev: &Dev, id: &str) -> String {
    dev.service
        .reveal(&Caller::User, id.to_string(), SecretField::Password)
        .await
        .expect("reveal")
        .value
        .to_string()
}

fn item_target(id: &str) -> Vec<Target> {
    vec![Target {
        kind: TargetKind::Item,
        id: id.to_string(),
    }]
}

impl Dev {
    /// The cleanup `maintenance` runs after a vault is opened.
    fn service_db_reconcile(&self) -> u32 {
        self.db()
            .write(|tx| tags::reconcile_tags(tx).map_err(haex_crdt::Error::from))
            .expect("reconcile")
    }
}

async fn attach(dev: &Dev, dir: &std::path::Path, id: &str, name: &str, bytes: &[u8]) {
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("write file");
    dev.service
        .attachment_add(&Caller::User, id.to_string(), Paths, chosen(&path))
        .await
        .expect("attach");
}

/// An entry with every kind of child: tags, custom fields, an attachment, snapshots.
async fn entry_with_children(dev: &Dev, dir: &std::path::Path) -> String {
    let id = create(dev, full_item("Loaded", &["a", "b"])).await;
    attach(dev, dir, &id, "file.txt", b"attached").await;
    id
}

fn row_counts(dev: &Dev) -> Vec<i64> {
    [
        "haex_passwords_item_details",
        "haex_passwords_item_tags",
        "haex_passwords_item_key_values",
        "haex_passwords_item_binaries",
        "haex_passwords_item_snapshots",
        "haex_passwords_snapshot_binaries",
        "haex_passwords_group_items",
    ]
    .iter()
    .map(|t| dev.count(&format!("SELECT COUNT(*) FROM {t}")))
    .collect()
}

/// Turns a login made through the service into a pass with a detail row and two codes in one
/// tracked transaction (the pass service comes with the next slice of spec 092).
fn make_pass(dev: &Dev, id: &str, parent: Option<&str>) {
    dev.db()
        .write(|tx| {
            tx.execute(
                "UPDATE haex_passwords_item_details SET kind = 'pass' WHERE id = ?1",
                params![id],
            )?;
            tx.execute(
                &format!(
                    "INSERT INTO haex_passwords_pass_details \
                     (id, item_id, pass_kind, start_at, start_zone, parent_id) \
                     VALUES (crdt_derived_id('{}', 'haex_passwords_pass_details', ?1), ?1, \
                     'ticket', '2030-05-01T19:00:00.000Z', 'Europe/London', ?2)",
                    haex_lib::sync::row_ids::ROW_ID_NAMESPACE
                ),
                params![id, parent],
            )?;
            for (n, format) in ["qr", "code128"].iter().enumerate() {
                tx.execute(
                    "INSERT INTO haex_passwords_pass_barcodes \
                     (id, item_id, format, value, label, position) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        format!("{id}-code-{n}"),
                        id,
                        format,
                        format!("{MARKER}-code-{n}"),
                        "Entry",
                        n as i64
                    ],
                )?;
            }
            Ok(())
        })
        .expect("make a pass");
}

fn pass_rows(dev: &Dev) -> (i64, i64) {
    (
        dev.count("SELECT COUNT(*) FROM haex_passwords_pass_details"),
        dev.count("SELECT COUNT(*) FROM haex_passwords_pass_barcodes"),
    )
}

async fn pass_through_service(dev: &Dev, title: &str) -> String {
    dev.service
        .pass_create(
            &Caller::User,
            PassInput {
                title: Some(title.to_owned()),
                codes: vec![serde_json::from_value(serde_json::json!({
                    "format": "qr", "value": format!("{MARKER}-{title}"), "position": 0
                }))
                .expect("a code")],
                ..PassInput::default()
            },
            None,
        )
        .await
        .expect("pass")
        .header
        .id
}

async fn link(dev: &Dev, id: &str, parent: &str) {
    let token = dev
        .service
        .get_item(&Caller::User, id.to_owned())
        .await
        .expect("get")
        .header
        .updated_at
        .expect("token");
    dev.service
        .pass_set_parent(&Caller::User, id.to_owned(), token, Some(parent.to_owned()))
        .await
        .expect("link");
}

/// The pass an item's link points to on this device, `None` for no link or no row.
fn parent_of(dev: &Dev, id: &str) -> Option<String> {
    dev.db()
        .with_connection(|c| {
            let mut stmt =
                c.prepare("SELECT parent_id FROM haex_passwords_pass_details WHERE item_id = ?1")?;
            let rows = stmt.query_map(params![id], |r| r.get::<_, Option<String>>(0))?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .expect("parent")
        .into_iter()
        .next()
        .flatten()
}
