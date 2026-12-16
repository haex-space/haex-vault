//! Tests for the update to one profile each (spec 083 PR N, T117, FR-036): what it deletes, what it
//! keeps, who is told, and that no device brings a removed membership back.

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::one_profile::{self, notice, Update, ACTIVE_PROFILE_KEY};
use super::test_support::{provider_with_models, registered, vault, Vault};
use super::{resolve, scoped_member_id, store, Subject};
use crate::mcp_server::grants::{default_rights, Rights};
use crate::storage::preferences::{self, PrefScope};
use crate::storage::query::{self, Query};
use crate::sync::test_support::Device;
use crate::vault_gate::VaultDb;

/// A profile that gives nothing, so that it differs from the factory rights of "Standard".
async fn strict_profile(db: &VaultDb) -> Uuid {
    let id = Uuid::new_v4();
    db.write(move |tx| {
        store::create_profile(tx, id, "strict")?;
        store::set_rights(tx, id, &Rights::default())
    })
    .await
    .expect("a profile");
    id
}

/// A member row the way PR H and PR M wrote it: the id derives from the subject and the profile.
fn old_row(tx: &mut haex_crdt::CrdtTransaction<'_>, subject: &Subject, profile: Uuid) {
    tx.execute(
        "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
        params![
            scoped_member_id(subject, profile),
            subject.key(),
            profile.to_string()
        ],
    )
    .expect("an old row");
}

async fn old_rows(db: &VaultDb, rows: Vec<(Subject, Uuid)>, active: Option<Uuid>) {
    db.write(move |tx| {
        for (subject, profile) in &rows {
            old_row(tx, subject, *profile);
        }
        if let Some(active) = active {
            preferences::insert_or_update(
                tx,
                PrefScope::Vault,
                ACTIVE_PROFILE_KEY,
                &active.to_string(),
            )?;
        }
        Ok(())
    })
    .await
    .expect("old rows");
}

async fn run(v: &Vault) -> Update {
    let device = v.device;
    v.db.write(move |tx| one_profile::run(tx, device))
        .await
        .expect("the update")
}

fn rows_of(v: &Vault, subject: &Subject) -> usize {
    let key = subject.key();
    query::read(&v.db, move |q| {
        Ok(q.query_row(
            "SELECT COUNT(*) FROM haex_agent_profile_members WHERE subject = ?1",
            params![key],
            |row| row.get::<_, i64>(0),
        )?
        .unwrap_or(0))
    })
    .expect("rows") as usize
}

fn rights_of(v: &Vault, subject: &Subject) -> Rights {
    let subject = subject.clone();
    query::read(&v.db, move |q| resolve::rights_of(q, &subject)).expect("rights")
}

fn notice_of(v: &Vault) -> Option<usize> {
    let device = v.device;
    query::read(&v.db, move |q| notice::pending(q, device)).expect("notice")
}

fn active_set(v: &Vault) -> bool {
    query::read(&v.db, |q| {
        preferences::get(q, PrefScope::Vault, ACTIVE_PROFILE_KEY)
    })
    .expect("preference")
    .is_some()
}

#[tokio::test]
async fn a_model_in_a_profile_under_a_provider_in_standard_changes_and_is_told() {
    let v = vault();
    let (_, models) = provider_with_models(&v, "API", &["m"]).await;
    let model = Subject::Model(models[0].clone());
    let strict = strict_profile(&v.db).await;
    old_rows(&v.db, vec![(model.clone(), strict)], Some(strict)).await;

    let update = run(&v).await;

    assert_eq!(
        update,
        Update {
            deleted: 1,
            changed: 1
        }
    );
    assert_eq!(rows_of(&v, &model), 0);
    assert!(!active_set(&v));
    assert_eq!(rights_of(&v, &model), default_rights());
    assert_eq!(notice_of(&v), Some(1));
}

#[tokio::test]
async fn a_provider_in_two_profiles_falls_to_standard_with_its_models() {
    let v = vault();
    let (provider, models) = provider_with_models(&v, "API", &["a", "b"]).await;
    let (one, two) = (strict_profile(&v.db).await, strict_profile(&v.db).await);
    let subject = Subject::Provider(provider);
    old_rows(
        &v.db,
        vec![(subject.clone(), one), (subject.clone(), two)],
        Some(one),
    )
    .await;

    let update = run(&v).await;

    // Both models had the rights of `one` while it was active; now they have those of "Standard".
    assert_eq!(
        update,
        Update {
            deleted: 2,
            changed: 2
        }
    );
    assert_eq!(rows_of(&v, &subject), 0);
    for model in models {
        assert_eq!(rights_of(&v, &Subject::Model(model)), default_rights());
    }
    assert_eq!(notice_of(&v), Some(2));
}

#[tokio::test]
async fn an_agent_in_two_profiles_falls_to_standard_where_it_had_no_right() {
    let v = vault();
    let agent = Subject::Agent(registered(&v, "agent").await);
    let (one, two) = (strict_profile(&v.db).await, strict_profile(&v.db).await);
    old_rows(
        &v.db,
        vec![(agent.clone(), one), (agent.clone(), two)],
        None,
    )
    .await;

    let update = run(&v).await;

    assert_eq!(
        update,
        Update {
            deleted: 2,
            changed: 1
        }
    );
    assert_eq!(rights_of(&v, &agent), default_rights());
    assert_eq!(notice_of(&v), Some(1));
}

#[tokio::test]
async fn a_single_membership_stays_and_nothing_is_told_when_no_rights_changed() {
    let v = vault();
    let agent = Subject::Agent(registered(&v, "agent").await);
    let (provider, models) = provider_with_models(&v, "API", &["m"]).await;
    let (strict, other) = (strict_profile(&v.db).await, strict_profile(&v.db).await);
    let provider = Subject::Provider(provider);
    old_rows(
        &v.db,
        vec![(agent.clone(), strict), (provider.clone(), other)],
        None,
    )
    .await;

    let update = run(&v).await;

    assert_eq!(update, Update::default());
    assert_eq!(rows_of(&v, &agent), 1);
    assert_eq!(rows_of(&v, &provider), 1);
    assert_eq!(rights_of(&v, &agent), Rights::default());
    assert_eq!(
        rights_of(&v, &Subject::Model(models[0].clone())),
        Rights::default()
    );
    assert_eq!(notice_of(&v), None);
}

#[tokio::test]
async fn a_row_that_names_standard_stays() {
    let v = vault();
    let agent = Subject::Agent(registered(&v, "agent").await);
    old_rows(
        &v.db,
        vec![(agent.clone(), super::STANDARD_PROFILE_ID)],
        None,
    )
    .await;

    assert_eq!(run(&v).await, Update::default());
    assert_eq!(rows_of(&v, &agent), 1);
}

#[tokio::test]
async fn the_preference_alone_is_deleted_and_counts_when_a_providers_models_gain_its_profile() {
    let v = vault();
    let (provider, models) = provider_with_models(&v, "API", &["m"]).await;
    let strict = strict_profile(&v.db).await;
    let provider = Subject::Provider(provider);
    // Another profile is active, so the model was in "Standard" although its provider is in `strict`.
    let active = strict_profile(&v.db).await;
    old_rows(&v.db, vec![(provider.clone(), strict)], Some(active)).await;

    let update = run(&v).await;

    assert_eq!(
        update,
        Update {
            deleted: 0,
            changed: 1
        }
    );
    assert!(!active_set(&v));
    assert_eq!(rows_of(&v, &provider), 1);
    assert_eq!(
        rights_of(&v, &Subject::Model(models[0].clone())),
        Rights::default()
    );
    assert_eq!(notice_of(&v), Some(1));
}

#[tokio::test]
async fn a_second_run_changes_nothing_and_shows_no_notice() {
    let v = vault();
    let (_, models) = provider_with_models(&v, "API", &["m"]).await;
    let strict = strict_profile(&v.db).await;
    old_rows(
        &v.db,
        vec![(Subject::Model(models[0].clone()), strict)],
        Some(strict),
    )
    .await;
    run(&v).await;
    let device = v.device;
    v.db.write(move |tx| notice::dismiss(tx, device))
        .await
        .expect("dismissed");
    assert_eq!(notice_of(&v), None);

    assert_eq!(run(&v).await, Update::default());
    assert_eq!(notice_of(&v), None);
}

#[tokio::test]
async fn the_wiring_of_the_open_runs_the_update() {
    let v = vault();
    let (provider, _) = provider_with_models(&v, "API", &["m"]).await;
    let (one, two) = (strict_profile(&v.db).await, strict_profile(&v.db).await);
    let subject = Subject::Provider(provider);
    old_rows(
        &v.db,
        vec![(subject.clone(), one), (subject.clone(), two)],
        None,
    )
    .await;

    let db = v.db.clone();
    tokio::task::spawn_blocking(move || {
        crate::storage::maintenance::run_after_open(&db.database())
    })
    .await
    .expect("maintenance");

    assert_eq!(rows_of(&v, &subject), 0);
}

#[test]
fn a_late_device_does_not_bring_back_a_removed_membership_and_records_no_notice() {
    let (a, b) = (Device::new(), Device::new());
    let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
    let provider = Subject::Provider(Uuid::new_v4());
    a.db()
        .write(|tx| {
            store::create_profile(tx, one, "one")?;
            store::create_profile(tx, two, "two")?;
            old_row(tx, &provider, one);
            old_row(tx, &provider, two);
            Ok(())
        })
        .expect("the old state");
    b.pull_from(&a);
    let count = |device: &Device| {
        let key = provider.key();
        query::read(device.db(), move |q| {
            Ok(q.query_row(
                "SELECT COUNT(*) FROM haex_agent_profile_members WHERE subject = ?1",
                params![key],
                |row| row.get::<_, i64>(0),
            )?
            .unwrap_or(0))
        })
        .expect("count")
    };
    assert_eq!(count(&b), 2);

    let device_a = a.db().device_id();
    a.db()
        .write(move |tx| one_profile::run(tx, device_a))
        .expect("the update on A");
    b.pull_from(&a);

    assert_eq!(count(&b), 0);
    let device_b = b.db().device_id();
    assert_eq!(
        query::read(b.db(), move |q| notice::pending(q, device_b)).expect("notice"),
        None
    );
    // B runs the update later: nothing is left to delete or to tell, and nothing is written back.
    let update = b
        .db()
        .write(move |tx| one_profile::run(tx, device_b))
        .expect("the update on B");
    assert_eq!(update, Update::default());
    a.pull_from(&b);
    assert_eq!(count(&a), 0);
}
