//! The knowledge-base settings as one vault-wide row of `preferences` (haex-brain T069), against
//! real temporary vaults.

use std::collections::BTreeMap;

use brain_core::claim::ClaimType;
use brain_core::settings::Settings;
use haex_crdt::rusqlite::params;

use super::{load, read, set, write, KEY};
use crate::identity::VAULT_SCOPE_UUID;
use crate::remote_storage::test_support::vault;
use crate::storage::preferences::{self, PrefScope};
use crate::storage::query::Query;
use crate::vault_gate::VaultDb;

fn chosen() -> Settings {
    Settings {
        permitted_sources: vec!["https://developer.mozilla.org".to_owned()],
        max_revision_attempts: 5,
        archive_report_max_age_days: 7,
        freshness: BTreeMap::from([(ClaimType::MeasuredValue, 365)]),
    }
}

fn row(db: &VaultDb) -> Settings {
    db.read_blocking(|q| read(q)).unwrap()
}

fn put_raw(db: &VaultDb, value: &'static str) {
    db.write_blocking(move |tx| preferences::insert_or_update(tx, PrefScope::Vault, KEY, value))
        .unwrap();
}

/// The scope the row is stored under, as its raw text.
fn stored_scope(db: &VaultDb) -> Option<String> {
    db.read_blocking(|q| {
        q.query_row(
            "SELECT vault_device_uuid FROM preferences WHERE key = ?1",
            params![KEY],
            |row| row.get::<_, String>(0),
        )
    })
    .unwrap()
}

#[test]
fn a_vault_without_a_row_reads_the_defaults_of_brain_core() {
    let (_dir, db) = vault();

    let settings = row(&db);

    assert_eq!(settings, Settings::default());
    assert!(
        settings.permitted_sources.is_empty(),
        "nothing is permitted"
    );
    assert_eq!(settings.max_revision_attempts, 3);
    assert_eq!(settings.archive_report_max_age_days, 30);
    assert!(settings.freshness.is_empty());
}

#[test]
fn the_settings_are_one_row_for_the_whole_vault_and_round_trip() {
    let (_dir, db) = vault();

    db.write_blocking(|tx| write(tx, &chosen())).unwrap();

    assert_eq!(row(&db), chosen());
    assert_eq!(
        stored_scope(&db).as_deref(),
        Some(VAULT_SCOPE_UUID.to_string().as_str())
    );
}

#[test]
fn the_row_holds_the_keys_of_brain_core() {
    let (_dir, db) = vault();
    put_raw(
        &db,
        r#"{"permitted_sources":["https://example.org"],"freshness":{"software_behaviour":90}}"#,
    );

    let settings = row(&db);

    assert_eq!(settings.permitted_sources, vec!["https://example.org"]);
    assert_eq!(
        settings.freshness.get(&ClaimType::SoftwareBehaviour),
        Some(&90)
    );
    assert_eq!(
        settings.max_revision_attempts, 3,
        "a missing key is its default"
    );
}

#[test]
fn a_row_that_cannot_be_used_counts_as_absent() {
    let (_dir, db) = vault();
    for broken in [
        "{ not json",
        "[]",
        r#"{"max_revison_attempts":5}"#,
        r#"{"max_revision_attempts":0}"#,
        r#"{"archive_report_max_age_days":0}"#,
        r#"{"permitted_sources":["  "]}"#,
        r#"{"freshness":{"event":0}}"#,
        r#"{"freshness":{"rumour":30}}"#,
    ] {
        put_raw(&db, broken);
        assert_eq!(row(&db), Settings::default(), "{broken}");
    }
}

#[tokio::test]
async fn the_settings_default_and_are_kept_in_the_vault() {
    let (_dir, db) = vault();
    assert_eq!(load(&db).await.unwrap(), Settings::default());

    let kept = set(&db, Settings::default(), chosen()).await.unwrap();

    assert_eq!(kept, chosen());
    assert_eq!(load(&db).await.unwrap(), chosen());
}

#[tokio::test]
async fn settings_that_are_not_valid_change_nothing() {
    let (_dir, db) = vault();
    set(&db, Settings::default(), chosen()).await.unwrap();
    let bad = Settings {
        max_revision_attempts: 0,
        ..chosen()
    };

    assert!(set(&db, chosen(), bad).await.is_err());

    assert_eq!(load(&db).await.unwrap(), chosen());
}

#[tokio::test]
async fn edits_from_stale_settings_preserve_unrelated_remote_changes() {
    let (_dir, db) = vault();
    let stale = Settings::default();
    let remote = Settings {
        permitted_sources: vec!["https://example.org".to_owned()],
        ..Settings::default()
    };
    set(&db, stale.clone(), remote.clone()).await.unwrap();

    let local = Settings {
        max_revision_attempts: 8,
        ..stale.clone()
    };
    let kept = set(&db, stale, local).await.unwrap();

    assert_eq!(kept.permitted_sources, remote.permitted_sources);
    assert_eq!(kept.max_revision_attempts, 8);
}

#[tokio::test]
async fn stale_source_removal_keeps_sources_added_on_another_device() {
    let (_dir, db) = vault();
    let initial = Settings {
        permitted_sources: vec!["https://remove.example".to_owned()],
        ..Settings::default()
    };
    set(&db, Settings::default(), initial.clone())
        .await
        .unwrap();
    let remote = Settings {
        permitted_sources: vec![
            "https://remove.example".to_owned(),
            "https://keep.example".to_owned(),
        ],
        ..initial.clone()
    };
    set(&db, initial.clone(), remote).await.unwrap();
    let local = Settings {
        permitted_sources: Vec::new(),
        ..initial.clone()
    };

    let kept = set(&db, initial, local).await.unwrap();

    assert_eq!(kept.permitted_sources, ["https://keep.example"]);
}
