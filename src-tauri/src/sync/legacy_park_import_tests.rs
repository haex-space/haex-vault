//! The move of parked groups and progress into haex-crdt (spec 118, FR-011, US2 scenario 5).

use haex_crdt::rusqlite::params;
use haex_crdt::{ColumnChange, Database, HeldReason};
use uuid::Uuid;

use super::*;
use crate::extensions::sql::test_support::{own, t};
use crate::identity::{installation_id_path, HaexBootstrap};
use crate::instances::vault_config::vault_config_with;
use crate::storage::query;

/// A vault with the provider of the app, as an update opens it, in `dir`.
fn open(dir: &std::path::Path) -> Database {
    let bootstrap = HaexBootstrap::new(installation_id_path(dir));
    Database::open(vault_config_with(
        &Uuid::new_v4().to_string(),
        &dir.join("vault.db"),
        bootstrap,
        true,
    ))
    .expect("open")
}

/// An HLC of `origin` at `time`.
fn hlc(origin: Uuid, time: u64) -> String {
    format!("{time}/{:x}", u128::from_le_bytes(*origin.as_bytes()))
}

/// The unsigned changes a parked group carried: one row of the extension's table at `hlc`.
fn group(origin: Uuid, hlc: &str, id: &str) -> Vec<ColumnChange> {
    ["title", "body"]
        .iter()
        .map(|column| ColumnChange {
            table_name: t("t:pages"),
            row_pks: format!(r#"{{"id":"{id}"}}"#),
            column_name: (*column).to_owned(),
            hlc_timestamp: hlc.to_owned(),
            value: serde_json::json!(format!("{column} of {id}")),
            device_id: origin.to_string(),
            sig: None,
            delivered_at: None,
        })
        .collect()
}

/// Parks `changes` the way the old receiver did.
fn park(db: &Database, origin: Uuid, hlc: &str, reason: &str, changes: &[ColumnChange]) {
    let blob = serde_json::to_vec(changes).expect("blob");
    let tables = serde_json::to_string(&[t("t:pages")]).expect("tables");
    db.write(|tx| {
        tx.execute(
            "INSERT INTO sync_parked_groups_no_sync (origin, hlc, extension_prefix, tables, \
             group_blob, bytes, reason, parked_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)",
            params![
                origin.to_string(),
                hlc,
                own().to_string(),
                tables,
                blob,
                i64::try_from(blob.len()).unwrap_or(i64::MAX),
                reason
            ],
        )
        .map(drop)
    })
    .expect("park");
}

fn store_progress(db: &Database, origin: Uuid, hlc: &str) {
    db.write(|tx| {
        tx.execute(
            "INSERT INTO sync_progress_no_sync (origin, max_hlc) VALUES (?1, ?2)",
            params![origin.to_string(), hlc],
        )
        .map(drop)
    })
    .expect("progress");
}

fn has_table(db: &Database, name: &str) -> bool {
    query::read(db, |r| {
        r.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![name],
            |row| row.get::<_, i64>(0),
        )
    })
    .expect("schema")
        == Some(1)
}

#[test]
fn parked_groups_and_progress_move_into_the_crate_and_the_tables_go() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path());
    let a = db.device_id();
    let b = Uuid::new_v4();
    let (missing, waiting, refetch) = (
        hlc(a, 7_000_000_000_000_000_100),
        hlc(a, 7_000_000_000_000_000_200),
        hlc(a, 7_000_000_000_000_000_300),
    );
    park(&db, a, &missing, "missing_table", &group(a, &missing, "p1"));
    park(&db, a, &waiting, "after_parked", &group(a, &waiting, "p2"));
    park(&db, a, &refetch, "refetch", &group(a, &refetch, "p3"));
    let (top_a, top_b) = (
        hlc(a, 7_000_000_000_000_000_900),
        hlc(b, 7_000_000_000_000_000_800),
    );
    store_progress(&db, a, &top_a);
    store_progress(&db, b, &top_b);

    let imported = import(&db).expect("import");

    assert_eq!(
        imported,
        Imported {
            groups: 3,
            skipped: 0,
            origins: 2
        }
    );
    // The crate holds every group with the extension as its scope, in HLC order per origin.
    let mut held = db.held_groups().expect("held");
    held.sort_by(|x, y| x.hlc.cmp(&y.hlc));
    assert_eq!(
        held.iter()
            .map(|g| (g.hlc.as_str(), g.scope.as_deref(), g.refetch))
            .collect::<Vec<_>>(),
        vec![
            (missing.as_str(), Some(own().to_string()).as_deref(), false),
            (waiting.as_str(), Some(own().to_string()).as_deref(), false),
            (refetch.as_str(), Some(own().to_string()).as_deref(), true),
        ]
    );
    assert!(held.iter().all(|g| g.tables == [t("t:pages")]));
    // Nothing is fetched again: the crate's progress is the stored vector.
    assert_eq!(
        db.progress().expect("progress"),
        Vector::from([(a, top_a), (b, top_b)])
    );
    assert!(!has_table(&db, PARKED_TABLE));
    assert!(!has_table(&db, PROGRESS_TABLE));
    // Signed with the device key, the groups survive the retry that every schema write runs:
    // the crate would refuse an unsigned change there and drop it.
    let outcome = db.retry_held().expect("retry");
    assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
    assert_eq!(db.held_groups().expect("held").len(), 3);
}

#[test]
fn a_second_run_and_a_vault_without_parked_groups_change_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path());
    // A new vault: the tables exist and are empty.
    assert!(has_table(&db, PARKED_TABLE));
    assert_eq!(import(&db).expect("import"), Imported::default());
    assert!(!has_table(&db, PARKED_TABLE));
    assert!(!has_table(&db, PROGRESS_TABLE));
    assert_eq!(import(&db).expect("import"), Imported::default());
    assert!(db.held_groups().expect("held").is_empty());
}

#[test]
fn a_group_that_cannot_be_read_is_skipped_and_the_rest_moves() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path());
    let a = db.device_id();
    let (broken, good) = (
        hlc(a, 7_000_000_000_000_000_100),
        hlc(a, 7_000_000_000_000_000_200),
    );
    park(&db, a, &good, "missing_table", &group(a, &good, "p2"));
    db.write(|tx| {
        tx.execute(
            "INSERT INTO sync_parked_groups_no_sync (origin, hlc, extension_prefix, tables, \
             group_blob, bytes, reason, parked_at) VALUES (?1, ?2, ?3, '[]', x'7b', 1, \
             'missing_table', 1)",
            params![a.to_string(), broken, own().to_string()],
        )
        .map(drop)
    })
    .expect("park");
    let (other, top) = (Uuid::new_v4(), hlc(a, 7_000_000_000_000_000_900));
    let top_other = hlc(other, 7_000_000_000_000_000_800);
    store_progress(&db, a, &top);
    store_progress(&db, other, &top_other);

    let imported = import(&db).expect("import");

    assert_eq!((imported.groups, imported.skipped), (1, 1));
    assert!(!has_table(&db, PARKED_TABLE));
    // The origin of the row that was lost keeps no stored progress, so its peers send it again;
    // another origin keeps its progress.
    let progress = db.progress().expect("progress");
    assert!(
        progress
            .get(&a)
            .is_none_or(|reached| haex_crdt::compare_hlc_strings(reached, &top).is_lt()),
        "{progress:?}"
    );
    assert_eq!(progress.get(&other), Some(&top_other));
    assert_eq!(imported.origins, 1);
}

#[test]
fn a_foreign_unsigned_group_stays_in_the_legacy_tables() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path());
    let foreign = Uuid::new_v4();
    let at = hlc(foreign, 7_000_000_000_000_000_100);
    park(
        &db,
        foreign,
        &at,
        "missing_table",
        &group(foreign, &at, "p1"),
    );

    assert!(import(&db).is_err());
    assert!(has_table(&db, PARKED_TABLE));
    assert!(has_table(&db, PROGRESS_TABLE));
    assert!(db.held_groups().expect("held").is_empty());
}

#[test]
fn a_change_that_is_signed_already_keeps_its_signature() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path());
    let a = db.device_id();
    let at = hlc(a, 7_000_000_000_000_000_100);
    let mut changes = group(a, &at, "p1");
    changes[0].sig = Some(serde_json::json!("0a0b"));
    let signer = DeviceSigner::of(&db)
        .expect("registry lock")
        .expect("signer");

    let imported = imported_group(
        &signer,
        Parked {
            hlc: at,
            prefix: own().to_string(),
            tables: "[]".to_owned(),
            blob: serde_json::to_vec(&changes).expect("blob"),
            reason: "missing_table".to_owned(),
        },
    )
    .expect("signing succeeds")
    .expect("a group");

    assert_eq!(imported.changes[0].sig, Some(serde_json::json!("0a0b")));
    let own_signature = imported.changes[1].sig.as_ref().and_then(|s| s.as_str());
    assert!(
        own_signature.is_some_and(|hex| crate::sync::column_signer::parse_signature(hex).is_some())
    );
}

#[test]
fn every_old_reason_has_its_hold() {
    let a = Uuid::new_v4();
    let at = hlc(a, 7_000_000_000_000_000_100);
    let changes = group(a, &at, "p1");
    let tables = [t("t:pages")];
    let reason = |old: &str| reason_of(old, &tables, &changes);

    assert_eq!(
        reason("missing_table"),
        (HeldReason::MissingTable(t("t:pages")), false)
    );
    assert_eq!(
        reason("missing_column"),
        (
            HeldReason::MissingColumn {
                table: t("t:pages"),
                column: "title".to_owned()
            },
            false
        )
    );
    assert_eq!(reason("after_parked"), (HeldReason::AfterHeld, false));
    assert_eq!(
        reason("awaiting_purge"),
        (HeldReason::Policy("awaiting_purge".to_owned()), false)
    );
    assert_eq!(
        reason("dev_version"),
        (HeldReason::Policy("dev_version".to_owned()), false)
    );
    assert_eq!(reason("refetch"), (HeldReason::Refetch, true));
}
