//! Tests for writing an import (spec 034, US7, R12): the entries arrive with the times of the
//! source, a fatal error or a cancel leaves no row behind in any table, a problem at one place does
//! not stop the run, duplicates follow the user's choice, the trash and the history arrive.

#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use haex_crdt::rusqlite::params;
use haex_crdt::Database;
use zeroize::Zeroizing;

use crate::error::HaexError;
use crate::passwords::import::apply::{run, Control, OnDuplicate, Phase, Progress, Step};
use crate::passwords::import::{
    bitwarden, duplicate_key, preview, report, ExistingKeys, IconRef, ImportAttachment,
    ImportGroup, ImportItem, ImportModel, ImportState, Problem,
};
use crate::passwords::model::{AttentionKind, ImportReport, ItemInput};
use crate::passwords::passkeys::PasskeyInput;
use crate::passwords::test_support::open_test_vault;
use crate::vault_gate::{VaultDb, VaultGate};

#[path = "apply_bitwarden_fixture_tests.rs"]
mod bitwarden_fixture;
#[path = "apply_duplicates_and_existing_data_tests.rs"]
mod duplicates_and_existing_data;
#[path = "apply_rollback_and_attachments_tests.rs"]
mod rollback_and_attachments;

const MARKER: &str = "SECRET-MARKER-APPLY";

fn vault() -> (tempfile::TempDir, Database, VaultDb) {
    let (dir, db) = open_test_vault();
    let vault_db = VaultGate::new()
        .vault_db(Arc::new(db.clone()))
        .expect("open the gate");
    (dir, db, vault_db)
}

fn bitwarden() -> ImportModel {
    let path: PathBuf = [
        env!("CARGO_MANIFEST_DIR"),
        "tests",
        "fixtures",
        "passwords",
        "bitwarden.json",
    ]
    .iter()
    .collect();
    bitwarden::parse(&std::fs::read(path).expect("fixture")).expect("parse")
}

/// Row counts of every table of the password manager.
fn counts(db: &Database) -> BTreeMap<String, i64> {
    db.with_connection(|conn| {
        let names: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'haex_passwords_%'")?
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let mut map = BTreeMap::new();
        for name in names {
            let n: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {name}"), [], |r| r.get(0))?;
            map.insert(name, n);
        }
        Ok(map)
    })
    .expect("counts")
}

fn count(db: &Database, sql: &str) -> i64 {
    db.with_connection(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .expect("count")
}

fn text(db: &Database, sql: &str, arg: &str) -> Option<String> {
    db.with_connection(|c| Ok(c.query_row(sql, params![arg], |r| r.get::<_, Option<String>>(0))?))
        .expect("text")
}

struct Run {
    result: std::result::Result<ImportReport, HaexError>,
    events: Vec<Progress>,
}

async fn import(
    db: &VaultDb,
    model: ImportModel,
    existing: &ExistingKeys,
    on_duplicate: OnDuplicate,
    cancel_after_items: Option<u32>,
    inject: Option<&(dyn Fn(Step) -> Option<HaexError> + Send + Sync)>,
) -> Run {
    let cancel = AtomicBool::new(false);
    let events = Mutex::new(Vec::new());
    let progress = |p: Progress| {
        if let Some(limit) = cancel_after_items {
            if p.phase == Phase::Items && p.done >= limit {
                cancel.store(true, Ordering::SeqCst);
            }
        }
        events.lock().unwrap().push(p);
    };
    let control = Control {
        cancel: &cancel,
        progress: &progress,
        inject,
    };
    let result = run(db, model, existing, on_duplicate, &control).await;
    Run {
        result,
        events: events.into_inner().unwrap(),
    }
}

fn item(title: &str) -> ImportItem {
    ImportItem {
        title: Some(title.to_string()),
        username: Some("user".to_string()),
        password: Some(format!("{MARKER}-pw")),
        ..ImportItem::default()
    }
}

fn model_of(items: Vec<ImportItem>) -> ImportModel {
    ImportModel {
        items,
        ..ImportModel::default()
    }
}

fn failing_at(step: Step) -> impl Fn(Step) -> Option<HaexError> + Send + Sync {
    move |s| {
        (s == step).then(|| HaexError::CrdtInit {
            reason: "injected".to_string(),
        })
    }
}

fn with_attachments() -> ImportModel {
    let mut first = item("First");
    first.attachments = vec![ImportAttachment {
        file_name: "a.txt".into(),
        bytes: b"first file".to_vec(),
    }];
    first.icon = Some(IconRef::Custom(b"icon bytes".to_vec()));
    first.tags = vec!["fresh".into()];
    let mut second = item("Second");
    second.attachments = vec![ImportAttachment {
        file_name: "b.txt".into(),
        bytes: b"second file".to_vec(),
    }];
    second.history = vec![ImportState {
        modified_at: Some("2020-01-01T00:00:00.000Z".into()),
        data: crate::passwords::snapshots::SnapshotData {
            title: Some("Second".into()),
            ..Default::default()
        },
        attachments: vec![ImportAttachment {
            file_name: "old.txt".into(),
            bytes: b"old file".to_vec(),
        }],
    }];
    model_of(vec![first, second])
}

fn existing_with(title: &str) -> ExistingKeys {
    let mut keys = ExistingKeys::new();
    keys.insert(duplicate_key(Some(title), Some("user"), None));
    keys
}

fn passkey(credential: &str) -> PasskeyInput {
    PasskeyInput {
        item_id: None,
        credential_id: credential.to_string(),
        relying_party_id: "example.invalid".into(),
        relying_party_name: None,
        user_name: None,
        user_display_name: None,
        user_handle: String::new(),
        private_key: Zeroizing::new(format!("{MARKER}-key")),
        public_key: String::new(),
        algorithm: -7,
        sign_count: 0,
        is_discoverable: true,
        icon: None,
        color: None,
        nickname: None,
        created_at: None,
        last_used_at: None,
    }
}
