//! What a person does with the models of a provider (spec 121 FR-020 to FR-023): hide, add, rename
//! and remove. A hidden model and an added model both survive a refresh; a listed model cannot be
//! renamed or removed; removing an added model also takes it out of the hidden list and the favorites.

use std::collections::BTreeSet;
use std::sync::Arc;

use uuid::Uuid;

use super::provider_models::{
    add_model_in, remove_model_in, rename_model_in, set_hidden_in, MODEL_TEXT_MAX_CHARS,
};
use super::providers_tests::open_vault;
use crate::error::HaexError;
use crate::model_jobs::test_support::{model_row, provider, store_models};
use crate::storage::hidden_models;
use crate::storage::models::{self as models_store, SourceKind};
use crate::storage::preferences::{self, PrefScope};
use crate::storage::providers::{Provider, ProviderCapability, ProviderKind};
use crate::vault_gate::{VaultDb, VaultGate};

fn vault(dir: &std::path::Path) -> VaultDb {
    VaultGate::new()
        .vault_db(Arc::clone(&open_vault(dir)))
        .expect("open gate")
}

async fn server(db: &VaultDb, listed: &[&str]) -> Provider {
    let server = provider(ProviderKind::ApiKey, Some("http://localhost:1/v1"), None);
    let rows: Vec<_> = listed.iter().map(|m| model_row(&server, m, None)).collect();
    store_models(db, &server, &rows);
    server
}

fn names(db: &VaultDb, id: Uuid) -> Vec<String> {
    db.read_blocking(move |r| models_store::list_models_by_provider(r, id))
        .expect("models")
        .into_iter()
        .map(|m| m.name)
        .collect()
}

fn hidden(db: &VaultDb, id: Uuid) -> BTreeSet<String> {
    db.read_blocking(move |r| hidden_models::hidden_of(r, id))
        .expect("hidden")
}

/// What a refresh does: replaces the provider's models with `fresh`.
fn refresh(db: &VaultDb, server: &Provider, fresh: &[&str]) {
    let rows: Vec<_> = fresh.iter().map(|m| model_row(server, m, None)).collect();
    let id = server.id;
    db.write_blocking(move |tx| models_store::replace_provider_models(tx, id, &rows))
        .expect("refresh");
}

fn refused<T: std::fmt::Debug>(outcome: crate::error::Result<T>) -> String {
    match outcome {
        Err(HaexError::InvalidInput { reason }) => reason,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn hiding_keeps_the_model_listed_and_a_refresh_does_not_bring_it_back() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = server(&db, &["a", "b"]).await;
    let (a, b) = (format!("{}:a", server.id), format!("{}:b", server.id));

    set_hidden_in(&db, server.id, vec![a.clone()], true)
        .await
        .expect("hide");
    assert_eq!(hidden(&db, server.id), [a.clone()].into_iter().collect());
    assert_eq!(names(&db, server.id), ["a", "b"], "hiding deletes nothing");

    refresh(&db, &server, &["a", "b"]);
    assert_eq!(hidden(&db, server.id).len(), 1, "a refresh keeps it hidden");

    // The provider stops listing it: it stays recorded, so it is still hidden when it returns.
    refresh(&db, &server, &["b"]);
    assert_eq!(names(&db, server.id), ["b"]);
    assert!(hidden(&db, server.id).contains(&a));

    set_hidden_in(&db, server.id, vec![a.clone(), b], false)
        .await
        .expect("show");
    assert!(hidden(&db, server.id).is_empty());
}

#[tokio::test]
async fn a_model_of_another_provider_cannot_be_hidden_here() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = server(&db, &["a"]).await;

    let reason = refused(set_hidden_in(&db, server.id, vec!["other:a".into()], true).await);

    assert!(reason.contains("does not belong"), "{reason}");
    assert!(hidden(&db, server.id).is_empty());
}

#[tokio::test]
async fn an_added_model_is_offered_like_a_listed_one_and_survives_a_refresh() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = server(&db, &["a"]).await;

    let added = add_model_in(&db, server.id, "  gpt-next ".into(), Some(" Next ".into()))
        .await
        .expect("add");

    assert_eq!(added.id, format!("{}:gpt-next", server.id));
    assert_eq!(added.name, "Next");
    assert!(added.user_added && !added.hidden);
    refresh(&db, &server, &["a"]);
    refresh(&db, &server, &[]);
    assert_eq!(
        names(&db, server.id),
        ["Next"],
        "listed models go, the added stays"
    );
    let row = db
        .read_blocking({
            let id = added.id.clone();
            move |r| models_store::get_model(r, &id)
        })
        .expect("read")
        .expect("row");
    assert_eq!(row.source_kind, SourceKind::UserAdded);
}

#[tokio::test]
async fn an_added_model_reports_the_hidden_state_the_list_reports() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = server(&db, &["a"]).await;
    let gone = format!("{}:gone", server.id);
    // Hidden while listed, then a refresh stopped listing it: its hidden entry stays recorded.
    set_hidden_in(&db, server.id, vec![gone.clone()], true)
        .await
        .expect("hide");

    let added = add_model_in(&db, server.id, "gone".into(), None)
        .await
        .expect("add");

    assert_eq!(added.id, gone);
    assert!(
        added.hidden,
        "the added model is hidden, as a read of the list says"
    );
    assert_eq!(hidden(&db, server.id).len(), 1, "the preference is kept");
}

#[tokio::test]
async fn deleting_an_endpoint_deletes_the_models_the_person_added_too() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = server(&db, &["a"]).await;
    add_model_in(&db, server.id, "extra".into(), None)
        .await
        .expect("add");
    assert_eq!(names(&db, server.id).len(), 2);

    super::delete_provider_in(&db, server.id)
        .await
        .expect("delete the endpoint");

    assert!(
        names(&db, server.id).is_empty(),
        "no model row is left for a provider that is gone"
    );
}

#[tokio::test]
async fn an_added_model_without_a_name_is_shown_under_its_identifier() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = server(&db, &[]).await;

    let added = add_model_in(&db, server.id, "gpt-next".into(), Some("  ".into()))
        .await
        .expect("add");

    assert_eq!(added.name, "gpt-next");
}

#[tokio::test]
async fn adding_what_is_listed_or_wrong_is_refused() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = server(&db, &["a"]).await;
    let local = {
        let mut p = provider(ProviderKind::Local, None, None);
        p.capability = ProviderCapability::Chat;
        store_models(&db, &p, &[]);
        p
    };

    let listed = refused(add_model_in(&db, server.id, "a".into(), None).await);
    assert!(listed.contains("already listed"), "{listed}");
    refused(add_model_in(&db, server.id, "   ".into(), None).await);
    refused(add_model_in(&db, server.id, "x".repeat(MODEL_TEXT_MAX_CHARS + 1), None).await);
    refused(add_model_in(&db, server.id, "bad\nid".into(), None).await);
    refused(add_model_in(&db, Uuid::new_v4(), "x".into(), None).await);
    refused(add_model_in(&db, local.id, "x".into(), None).await);
    add_model_in(&db, server.id, "x".into(), None)
        .await
        .expect("once");
    refused(add_model_in(&db, server.id, "x".into(), None).await);
    assert_eq!(names(&db, server.id), ["a", "x"]);
}

#[tokio::test]
async fn only_an_added_model_can_be_renamed_or_removed() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = server(&db, &["a"]).await;
    let listed = format!("{}:a", server.id);
    let added = add_model_in(&db, server.id, "x".into(), None)
        .await
        .expect("add");

    refused(rename_model_in(&db, listed.clone(), "Renamed".into()).await);
    refused(remove_model_in(&db, listed).await);
    refused(rename_model_in(&db, added.id.clone(), "  ".into()).await);
    rename_model_in(&db, added.id.clone(), " Fresh ".into())
        .await
        .expect("rename");
    assert_eq!(names(&db, server.id), ["Fresh", "a"]);

    remove_model_in(&db, added.id).await.expect("remove");
    assert_eq!(names(&db, server.id), ["a"]);
}

#[tokio::test]
async fn removing_an_added_model_takes_it_out_of_the_hidden_list_and_the_favorites() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = server(&db, &["a"]).await;
    let kept = format!("{}:a", server.id);
    let added = add_model_in(&db, server.id, "x".into(), None)
        .await
        .expect("add");
    set_hidden_in(&db, server.id, vec![added.id.clone(), kept.clone()], true)
        .await
        .expect("hide");
    let favorites = serde_json::to_string(&[kept.as_str(), added.id.as_str()]).unwrap();
    db.write_blocking(move |tx| {
        preferences::insert_or_update(tx, PrefScope::Vault, "chat.model.favorites", &favorites)
            .map(drop)
    })
    .expect("favorites");

    remove_model_in(&db, added.id.clone())
        .await
        .expect("remove");

    assert_eq!(hidden(&db, server.id), [kept.clone()].into_iter().collect());
    let stored = db
        .read_blocking(|r| preferences::get(r, PrefScope::Vault, "chat.model.favorites"))
        .expect("read")
        .expect("favorites stay");
    assert_eq!(
        serde_json::from_str::<Vec<String>>(&stored).unwrap(),
        [kept]
    );
}

#[tokio::test]
async fn removing_a_provider_also_removes_its_hidden_list_and_keeps_another_providers() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let gone = server(&db, &["a"]).await;
    let kept = server(&db, &["b"]).await;
    for provider in [&gone, &kept] {
        let added = add_model_in(&db, provider.id, "x".into(), None)
            .await
            .expect("add");
        set_hidden_in(&db, provider.id, vec![added.id], true)
            .await
            .expect("hide");
    }

    super::delete_provider_in(&db, gone.id)
        .await
        .expect("delete");

    assert!(names(&db, gone.id).is_empty(), "listed and added models go");
    assert!(hidden(&db, gone.id).is_empty(), "so does the hidden list");
    assert_eq!(
        names(&db, kept.id),
        ["b", "x"],
        "another provider keeps its own"
    );
    assert_eq!(hidden(&db, kept.id).len(), 1);
}

#[tokio::test]
async fn removing_a_subscription_provider_removes_the_models_added_to_it() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let subscription = provider(ProviderKind::CliDelegate, None, None);
    store_models(&db, &subscription, &[]);
    let added = add_model_in(&db, subscription.id, "next".into(), None)
        .await
        .expect("add");
    set_hidden_in(&db, subscription.id, vec![added.id], true)
        .await
        .expect("hide");

    super::delete_provider_in(&db, subscription.id)
        .await
        .expect("delete");

    assert!(names(&db, subscription.id).is_empty());
    assert!(hidden(&db, subscription.id).is_empty());
}
