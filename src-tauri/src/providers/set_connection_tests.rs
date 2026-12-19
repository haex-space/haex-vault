//! Changing an endpoint's address and key (spec 121 FR-017, FR-018): the change is stored, the
//! models are read again, a failed read keeps the earlier models and says why, and the key never
//! comes back out.

use std::sync::Arc;

use serde_json::json;
use uuid::Uuid;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::providers_tests::open_vault;
use super::set_connection::{set_connection_with, SetConnectionArgs};
use super::OPENAI_COMPATIBLE;
use crate::error::HaexError;
use crate::storage::models as models_store;
use crate::storage::providers::{self as store, Provider, ProviderCapability, ProviderKind};
use crate::vault_gate::{ChildRegistry, VaultDb, VaultGate};

fn vault(dir: &std::path::Path) -> VaultDb {
    VaultGate::new()
        .vault_db(Arc::clone(&open_vault(dir)))
        .expect("open gate")
}

async fn serve(ids: &[&str], key: Option<&str>) -> MockServer {
    let server = MockServer::start().await;
    let data: Vec<_> = ids.iter().map(|id| json!({"id": id})).collect();
    let mock = Mock::given(method("GET")).and(path("/v1/models"));
    match key {
        Some(key) => mock.and(header("authorization", format!("Bearer {key}").as_str())),
        None => mock,
    }
    .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": data})))
    .mount(&server)
    .await;
    server
}

async fn endpoint(db: &VaultDb, url: &str, enabled: bool) -> Provider {
    let provider = Provider {
        id: Uuid::new_v4(),
        kind: ProviderKind::ApiKey,
        adapter: Some(OPENAI_COMPATIBLE.to_owned()),
        name: "School server".to_owned(),
        base_url: Some(url.to_owned()),
        credentials: Some(b"old-key".to_vec()),
        created_at: 0,
        capability: ProviderCapability::Chat,
        enabled,
        display_name: None,
    };
    let stored = provider.clone();
    db.write(move |tx| store::insert_provider(tx, &stored))
        .await
        .expect("insert");
    provider
}

fn args(id: Uuid) -> SetConnectionArgs {
    SetConnectionArgs {
        provider_id: id,
        base_url: None,
        api_key: None,
        clear_key: false,
    }
}

async fn change(
    db: &VaultDb,
    a: SetConnectionArgs,
) -> crate::error::Result<super::set_connection::SetConnectionResult> {
    set_connection_with(db, a, None, ChildRegistry::default()).await
}

fn row(db: &VaultDb, id: Uuid) -> Provider {
    db.read_blocking(move |r| store::get_provider(r, id))
        .expect("read")
        .expect("row")
}

fn model_names(db: &VaultDb, id: Uuid) -> Vec<String> {
    let mut names: Vec<String> = db
        .read_blocking(move |r| models_store::list_models_by_provider(r, id))
        .expect("models")
        .into_iter()
        .map(|m| m.name)
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_new_address_and_key_are_stored_and_the_models_read_again() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let old = serve(&["one"], None).await;
    let new = serve(&["two", "three"], Some("new-key")).await;
    let provider = endpoint(&db, &format!("{}/v1", old.uri()), true).await;

    let result = change(
        &db,
        SetConnectionArgs {
            base_url: Some(format!("  {}/v1 ", new.uri())),
            api_key: Some("new-key".into()),
            ..args(provider.id)
        },
    )
    .await
    .expect("change");

    assert_eq!(result.model_count, Some(2), "{:?}", result.refresh_error);
    assert!(result.refresh_error.is_none());
    assert!(result.provider.has_credentials);
    let stored = row(&db, provider.id);
    assert_eq!(stored.base_url, Some(format!("{}/v1", new.uri())));
    assert_eq!(stored.credentials, Some(b"new-key".to_vec()));
    assert_eq!(model_names(&db, provider.id), ["three", "two"]);
    // The row keeps its id and everything that is not the connection.
    assert_eq!(stored.name, "School server");
}

#[tokio::test]
async fn a_failed_read_keeps_the_models_and_says_why() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let old = serve(&["one"], None).await;
    let provider = endpoint(&db, &format!("{}/v1", old.uri()), true).await;
    change(&db, args_with_key(provider.id, "old-key"))
        .await
        .expect("first read");
    assert_eq!(model_names(&db, provider.id), ["one"]);

    let result = change(
        &db,
        SetConnectionArgs {
            base_url: Some("http://127.0.0.1:1/v1".into()),
            ..args(provider.id)
        },
    )
    .await
    .expect("the change itself succeeds");

    assert!(result.refresh_error.is_some());
    assert_eq!(result.model_count, None);
    assert_eq!(
        row(&db, provider.id).base_url.as_deref(),
        Some("http://127.0.0.1:1/v1")
    );
    assert_eq!(
        model_names(&db, provider.id),
        ["one"],
        "the earlier models stay"
    );
}

fn args_with_key(id: Uuid, key: &str) -> SetConnectionArgs {
    SetConnectionArgs {
        api_key: Some(key.into()),
        ..args(id)
    }
}

#[tokio::test]
async fn the_key_can_be_removed_and_is_never_sent_back() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = serve(&["one"], None).await;
    let provider = endpoint(&db, &format!("{}/v1", server.uri()), true).await;

    let result = change(
        &db,
        SetConnectionArgs {
            clear_key: true,
            ..args(provider.id)
        },
    )
    .await
    .expect("change");

    assert!(!result.provider.has_credentials);
    assert_eq!(row(&db, provider.id).credentials, None);
    let wire = serde_json::to_string(&result.provider).expect("json");
    assert!(!wire.contains("old-key"), "{wire}");
}

#[tokio::test]
async fn a_switched_off_endpoint_is_changed_but_not_contacted() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = endpoint(&db, "http://127.0.0.1:1/v1", false).await;

    let result = change(
        &db,
        SetConnectionArgs {
            base_url: Some("http://127.0.0.1:2/v1".into()),
            ..args(provider.id)
        },
    )
    .await
    .expect("change");

    assert_eq!(result.model_count, None);
    assert!(result.refresh_error.is_none());
    assert_eq!(
        row(&db, provider.id).base_url.as_deref(),
        Some("http://127.0.0.1:2/v1")
    );
}

#[tokio::test]
async fn wrong_input_is_refused_and_stores_nothing() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = endpoint(&db, "http://127.0.0.1:1/v1", true).await;
    let anthropic = {
        let mut p = provider.clone();
        p.id = Uuid::new_v4();
        p.adapter = Some("anthropic".to_owned());
        let stored = p.clone();
        db.write(move |tx| store::insert_provider(tx, &stored))
            .await
            .expect("insert");
        p
    };

    let refused = [
        SetConnectionArgs {
            base_url: Some("192.168.1.20:11434".into()),
            ..args(provider.id)
        },
        SetConnectionArgs {
            base_url: Some("http://user:pw@host/v1".into()),
            ..args(provider.id)
        },
        SetConnectionArgs {
            api_key: Some("  ".into()),
            ..args(provider.id)
        },
        SetConnectionArgs {
            api_key: Some("k".into()),
            clear_key: true,
            ..args(provider.id)
        },
        args(provider.id),
        SetConnectionArgs {
            base_url: Some("http://host/v1".into()),
            ..args(Uuid::new_v4())
        },
        SetConnectionArgs {
            base_url: Some("http://host/v1".into()),
            ..args(anthropic.id)
        },
    ];
    for refusal in refused {
        let outcome = change(&db, refusal).await;
        assert!(
            matches!(outcome, Err(HaexError::InvalidInput { .. })),
            "{outcome:?}"
        );
    }
    let stored = row(&db, provider.id);
    assert_eq!(stored.base_url.as_deref(), Some("http://127.0.0.1:1/v1"));
    assert_eq!(stored.credentials, Some(b"old-key".to_vec()));
}

#[tokio::test]
async fn a_read_that_began_at_the_old_address_does_not_replace_the_models() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let old = serve(&["from-old"], Some("old-key")).await;
    let new = serve(&["from-new"], Some("old-key")).await;
    let provider = endpoint(&db, &format!("{}/v1", old.uri()), true).await;
    // The snapshot a refresh started with, before the address changed.
    let stale = provider.clone();

    change(
        &db,
        SetConnectionArgs {
            base_url: Some(format!("{}/v1", new.uri())),
            ..args(provider.id)
        },
    )
    .await
    .expect("change");
    assert_eq!(model_names(&db, provider.id), ["from-new"]);

    let late = super::do_refresh_with(&db, &stale, None, ChildRegistry::default()).await;

    assert!(late.is_err(), "{late:?}");
    assert_eq!(model_names(&db, provider.id), ["from-new"]);
}

#[tokio::test]
async fn changing_the_address_leaves_the_rest_of_the_row_alone() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = serve(&["one"], Some("old-key")).await;
    let provider = endpoint(&db, "http://127.0.0.1:1/v1", true).await;
    db.write({
        let id = provider.id;
        move |tx| store::set_display_name(tx, id, Some("Mine"))
    })
    .await
    .expect("name");

    change(
        &db,
        SetConnectionArgs {
            base_url: Some(format!("{}/v1", server.uri())),
            ..args(provider.id)
        },
    )
    .await
    .expect("change");

    let stored = row(&db, provider.id);
    assert_eq!(stored.display_name.as_deref(), Some("Mine"));
    assert_eq!(stored.credentials, Some(b"old-key".to_vec()));
    assert!(stored.enabled);
}

#[tokio::test]
async fn a_key_the_server_echoes_in_its_error_is_not_returned() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(500).set_body_string("bad Bearer secret-key-123"))
        .mount(&server)
        .await;
    let provider = endpoint(&db, &format!("{}/v1", server.uri()), true).await;

    let result = change(&db, args_with_key(provider.id, "secret-key-123"))
        .await
        .expect("the change itself succeeds");

    let reason = result.refresh_error.expect("the read failed");
    assert!(!reason.contains("secret-key-123"), "{reason}");
    assert!(reason.contains("500") || reason.contains("bad"), "{reason}");
}

#[tokio::test]
async fn removing_an_endpoint_removes_the_models_it_listed() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let server = serve(&["one", "two"], Some("old-key")).await;
    let provider = endpoint(&db, &format!("{}/v1", server.uri()), true).await;
    change(&db, args_with_key(provider.id, "old-key"))
        .await
        .expect("read");
    assert_eq!(model_names(&db, provider.id).len(), 2);

    crate::providers::delete_provider_in(&db, provider.id)
        .await
        .expect("delete");

    assert!(model_names(&db, provider.id).is_empty());
}
