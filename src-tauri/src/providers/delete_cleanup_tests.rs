//! Removing a provider, or signing out of a subscription provider, removes its models and every
//! place that names one of them (spec 121 FR-019); another provider's rows stay. One test per
//! table for the removal, one each for a subscription provider and for the sign-out.

use std::path::Path;
use std::sync::Arc;

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::connect::write_delegate_provider;
use super::delete_provider_in;
use super::provider_models::{add_model_in, set_hidden_in};
use super::sign_out::sign_out_in;
use crate::agent_profiles::{store as profiles, Subject};
use crate::extensions::permissions::default_model;
use crate::extensions::permissions::store::{self, NewPermission};
use crate::extensions::registry::install::install;
use crate::model_jobs::test_support;
use crate::passwords::test_support::open_test_vault;
use crate::storage::hidden_models;
use crate::storage::known_devices;
use crate::storage::models::{self as models_store};
use crate::storage::preferences::{self, PrefScope};
use crate::storage::providers::{
    self as providers_store, Provider, ProviderCapability, ProviderKind,
};
use crate::storage::query::Query;
use crate::vault_gate::{VaultDb, VaultGate};

const FAVORITES: &str = "chat.model.favorites";

struct Fixture {
    _dir: tempfile::TempDir,
    db: VaultDb,
    extension: Uuid,
    gone: Uuid,
    kept: Uuid,
}

impl Fixture {
    fn model(&self, provider: Uuid, name: &str) -> String {
        format!("{provider}:{name}")
    }
}

async fn fixture() -> Fixture {
    let (dir, db) = open_test_vault();
    let db = VaultGate::new().vault_db(Arc::new(db)).expect("gate");
    let device = db
        .read_blocking(|q| known_devices::list_devices(q))
        .expect("devices")[0]
        .vault_device_uuid;
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/extension_bundles/good-notes-like.xt"),
    )
    .expect("fixture bundle");
    let extension = install(&db, &bytes, vec![], false, device, 1)
        .expect("install")
        .ids
        .extension_id;
    let (gone, kept) = (Uuid::new_v4(), Uuid::new_v4());
    for id in [gone, kept] {
        let provider = Provider {
            id,
            kind: ProviderKind::ApiKey,
            adapter: Some("openai_compatible".into()),
            name: "Server".into(),
            base_url: Some("http://127.0.0.1:1/v1".into()),
            credentials: None,
            created_at: 0,
            capability: ProviderCapability::Chat,
            enabled: true,
            display_name: None,
        };
        db.write(move |tx| providers_store::insert_provider(tx, &provider))
            .await
            .expect("provider");
    }
    Fixture {
        _dir: dir,
        db,
        extension,
        gone,
        kept,
    }
}

fn grant(f: &Fixture, model: &str) {
    let (ext, model) = (f.extension, model.to_owned());
    f.db.write_blocking(move |tx| {
        store::put(
            tx,
            ext,
            &NewPermission {
                kind: "model",
                action: "high",
                target: &model,
                status: "granted",
                declared: false,
                vault_device_uuid: Uuid::nil(),
            },
            1,
        )
        .map(|_| ())
        .map_err(|e| haex_crdt::Error::consumer(e.to_string()))
    })
    .expect("grant");
}

fn targets(f: &Fixture) -> Vec<String> {
    let ext = f.extension;
    let mut targets: Vec<String> =
        f.db.read_blocking(move |q| {
            store::rows_of(q, ext).map_err(|e| haex_crdt::Error::consumer(e.to_string()))
        })
        .expect("rows")
        .into_iter()
        .filter(|row| row.kind == "model")
        .map(|row| row.target)
        .collect();
    targets.sort();
    targets
}

#[tokio::test]
async fn the_models_and_the_grants_of_extensions_go() {
    let f = fixture().await;
    let (a, b) = (f.model(f.gone, "a"), f.model(f.kept, "b"));
    grant(&f, &a);
    grant(&f, &b);

    delete_provider_in(&f.db, f.gone).await.expect("delete");

    assert_eq!(targets(&f), [b]);
}

#[tokio::test]
async fn the_default_model_of_an_extension_goes_only_when_it_was_the_removed_ones() {
    let f = fixture().await;
    let (ext, own) = (f.extension, f.model(f.gone, "a"));
    f.db.write_blocking(move |tx| default_model::set(tx, ext, &own).map_err(Into::into))
        .expect("default");

    delete_provider_in(&f.db, f.gone).await.expect("delete");
    let after =
        f.db.read_blocking(move |q| {
            default_model::get(q, ext).map_err(|e| haex_crdt::Error::consumer(e.to_string()))
        })
        .expect("read");
    assert_eq!(after, None);

    let other = f.model(f.kept, "b");
    let expected = other.clone();
    f.db.write_blocking(move |tx| default_model::set(tx, ext, &other).map_err(Into::into))
        .expect("default");
    let removed_again = f.gone;
    delete_provider_in(&f.db, removed_again)
        .await
        .expect("noop");
    let still =
        f.db.read_blocking(move |q| {
            default_model::get(q, ext).map_err(|e| haex_crdt::Error::consumer(e.to_string()))
        })
        .expect("read");
    assert_eq!(still, Some(expected));
}

#[tokio::test]
async fn the_grants_of_a_development_version_go_too() {
    let f = fixture().await;
    let (dev, gone, kept) = (Uuid::new_v4(), f.model(f.gone, "a"), f.model(f.kept, "b"));
    f.db.write_blocking(move |tx| {
        tx.execute(
            "INSERT INTO dev_extensions_no_sync (id, public_key, name, display_name, enabled, \
             vault_device_uuid, project_path, dev_url, installed_at, updated_at) \
             VALUES (?1, 'k', 'dev', NULL, 1, ?2, '/p', 'http://localhost', 1, 1)",
            params![dev.to_string(), Uuid::nil().to_string()],
        )?;
        for (n, target) in [&gone, &kept].into_iter().enumerate() {
            tx.execute(
                "INSERT INTO dev_extension_permissions_no_sync \
                 (id, extension_id, kind, action, target, status, declared, vault_device_uuid, updated_at) \
                 VALUES (?1, ?2, 'model', 'high', ?3, 'granted', 0, ?4, 1)",
                params![format!("p{n}"), dev.to_string(), target, Uuid::nil().to_string()],
            )?;
        }
        Ok(())
    })
    .expect("dev rows");

    delete_provider_in(&f.db, f.gone).await.expect("delete");

    let left: Vec<String> =
        f.db.read_blocking(|q| {
            q.query_map(
                "SELECT target FROM dev_extension_permissions_no_sync",
                &[],
                |r| r.get::<_, String>(0),
            )
        })
        .expect("rows");
    assert_eq!(left, [f.model(f.kept, "b")]);
}

#[tokio::test]
async fn the_profile_membership_of_the_provider_and_of_its_models_goes() {
    let f = fixture().await;
    let profile = Uuid::new_v4();
    let (gone, kept) = (f.gone, f.kept);
    f.db.write_blocking(move |tx| {
        profiles::create_profile(tx, profile, "Work").map_err(|e| haex_crdt::Error::consumer(e.to_string()))?;
        profiles::set_membership(tx, &Subject::Provider(gone), profile)?;
        profiles::set_membership(tx, &Subject::Provider(kept), profile)?;
        // The row an older version wrote for one model.
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES ('legacy', ?1, ?2)",
            params![format!("model:{gone}:a"), profile.to_string()],
        )?;
        Ok(())
    })
    .expect("members");

    delete_provider_in(&f.db, f.gone).await.expect("delete");

    let subjects: Vec<String> =
        f.db.read_blocking(|q| {
            q.query_map("SELECT subject FROM haex_agent_profile_members", &[], |r| {
                r.get::<_, String>(0)
            })
        })
        .expect("rows");
    assert_eq!(subjects, [format!("provider:{kept}")]);
}

#[tokio::test]
async fn the_favorites_lose_the_models_of_the_provider_and_keep_the_others() {
    let f = fixture().await;
    let list = serde_json::to_string(&[
        f.model(f.gone, "a"),
        f.model(f.kept, "b"),
        "local-model".into(),
    ])
    .expect("json");
    f.db.write_blocking(move |tx| {
        preferences::insert_or_update(tx, PrefScope::Vault, FAVORITES, &list).map(|_| ())
    })
    .expect("favorites");

    delete_provider_in(&f.db, f.gone).await.expect("delete");

    let stored =
        f.db.read_blocking(|q| preferences::get(q, PrefScope::Vault, FAVORITES))
            .expect("read")
            .expect("still stored");
    let list: Vec<String> = serde_json::from_str(&stored).expect("json");
    assert_eq!(list, [f.model(f.kept, "b"), "local-model".to_owned()]);
}

#[tokio::test]
async fn the_models_table_loses_the_rows_of_the_provider_only() {
    let f = fixture().await;
    for provider in [f.gone, f.kept] {
        let mut owner =
            test_support::provider(ProviderKind::ApiKey, Some("http://127.0.0.1:1/v1"), None);
        owner.id = provider;
        let rows = vec![test_support::model_row(&owner, "x", None)];
        f.db.write_blocking(move |tx| models_store::replace_provider_models(tx, provider, &rows))
            .expect("models");
    }

    delete_provider_in(&f.db, f.gone).await.expect("delete");

    let (gone, kept) = (f.gone, f.kept);
    let counts =
        f.db.read_blocking(move |q| {
            Ok((
                models_store::list_models_by_provider(q, gone)?.len(),
                models_store::list_models_by_provider(q, kept)?.len(),
            ))
        })
        .expect("counts");
    assert_eq!(counts, (0, 1));
}

/// Everything the removal tests check one table at a time, set up for `provider` and `other` at once.
async fn name_provider_everywhere(f: &Fixture, provider: Uuid, other: Uuid) {
    let profile = Uuid::new_v4();
    let (ext, own, kept) = (f.extension, f.model(provider, "a"), f.model(other, "b"));
    grant(f, &own);
    grant(f, &kept);
    let list = serde_json::to_string(&[own.clone(), kept.clone()]).expect("json");
    f.db.write_blocking(move |tx| {
        default_model::set(tx, ext, &own).map_err(haex_crdt::Error::from)?;
        profiles::create_profile(tx, profile, "Work")
            .map_err(|e| haex_crdt::Error::consumer(e.to_string()))?;
        profiles::set_membership(tx, &Subject::Provider(provider), profile)?;
        profiles::set_membership(tx, &Subject::Provider(other), profile)?;
        preferences::insert_or_update(tx, PrefScope::Vault, FAVORITES, &list).map(|_| ())
    })
    .expect("names");
}

fn left_over(f: &Fixture) -> (Vec<String>, Option<String>, Vec<String>, Vec<String>) {
    let ext = f.extension;
    let default =
        f.db.read_blocking(move |q| {
            default_model::get(q, ext).map_err(|e| haex_crdt::Error::consumer(e.to_string()))
        })
        .expect("default");
    let subjects =
        f.db.read_blocking(|q| {
            q.query_map("SELECT subject FROM haex_agent_profile_members", &[], |r| {
                r.get::<_, String>(0)
            })
        })
        .expect("members");
    let favorites =
        f.db.read_blocking(|q| preferences::get(q, PrefScope::Vault, FAVORITES))
            .expect("favorites")
            .map(|stored| serde_json::from_str::<Vec<String>>(&stored).expect("json"))
            .unwrap_or_default();
    (targets(f), default, subjects, favorites)
}

#[tokio::test]
async fn removing_a_subscription_provider_takes_what_names_its_models_with_it() {
    let f = fixture().await;
    let provider = write_delegate_provider(&f.db, "claude", "Claude".into(), b"token".to_vec())
        .await
        .expect("connect");
    name_provider_everywhere(&f, provider.id, f.kept).await;

    delete_provider_in(&f.db, provider.id)
        .await
        .expect("delete");

    let (grants, default, subjects, favorites) = left_over(&f);
    assert_eq!(grants, [f.model(f.kept, "b")]);
    assert_eq!(default, None);
    assert_eq!(subjects, [format!("provider:{}", f.kept)]);
    assert_eq!(favorites, [f.model(f.kept, "b")]);
}

#[tokio::test]
async fn signing_out_takes_what_names_the_models_with_it_and_keeps_the_row() {
    let f = fixture().await;
    let provider = write_delegate_provider(&f.db, "claude", "Claude".into(), b"token".to_vec())
        .await
        .expect("connect");
    name_provider_everywhere(&f, provider.id, f.kept).await;

    sign_out_in(&f.db, "claude", || false)
        .await
        .expect("sign out");

    let (grants, default, subjects, favorites) = left_over(&f);
    assert_eq!(grants, [f.model(f.kept, "b")]);
    assert_eq!(default, None);
    assert_eq!(subjects, [format!("provider:{}", f.kept)]);
    assert_eq!(favorites, [f.model(f.kept, "b")]);
    let id = provider.id;
    let row =
        f.db.read_blocking(move |q| providers_store::get_provider(q, id))
            .expect("read");
    assert!(
        row.is_some_and(|row| row.credentials.is_none()),
        "the row stays, signed out"
    );
}

#[tokio::test]
async fn removing_a_provider_takes_the_added_models_and_the_hidden_list_with_it() {
    let f = fixture().await;
    for provider in [f.gone, f.kept] {
        let added = add_model_in(&f.db, provider, "added".into(), None)
            .await
            .expect("add");
        set_hidden_in(&f.db, provider, vec![added.id], true)
            .await
            .expect("hide");
    }

    delete_provider_in(&f.db, f.gone).await.expect("delete");

    let (gone, kept) = (f.gone, f.kept);
    let (rows, hidden) =
        f.db.read_blocking(move |q| {
            Ok((
                (
                    models_store::list_models_by_provider(q, gone)?.len(),
                    models_store::list_models_by_provider(q, kept)?.len(),
                ),
                (
                    hidden_models::hidden_of(q, gone)?.len(),
                    hidden_models::hidden_of(q, kept)?.len(),
                ),
            ))
        })
        .expect("read");
    assert_eq!(rows, (0, 1), "the added model of the removed provider goes");
    assert_eq!(hidden, (0, 1), "so does its hidden list; another one stays");
}

#[tokio::test]
async fn signing_out_keeps_the_models_the_person_added_and_what_is_hidden() {
    let f = fixture().await;
    let provider = write_delegate_provider(&f.db, "claude", "Claude".into(), b"token".to_vec())
        .await
        .expect("connect");
    let added = add_model_in(&f.db, provider.id, "next".into(), None)
        .await
        .expect("add");
    set_hidden_in(&f.db, provider.id, vec![added.id.clone()], true)
        .await
        .expect("hide");

    sign_out_in(&f.db, "claude", || false)
        .await
        .expect("sign out");

    let id = provider.id;
    let (rows, hidden) =
        f.db.read_blocking(move |q| {
            Ok((
                models_store::list_models_by_provider(q, id)?,
                hidden_models::hidden_of(q, id)?,
            ))
        })
        .expect("read");
    assert_eq!(rows.iter().map(|m| &m.id).collect::<Vec<_>>(), [&added.id]);
    assert!(
        hidden.contains(&added.id),
        "a re-sign-in finds it hidden still"
    );
}
