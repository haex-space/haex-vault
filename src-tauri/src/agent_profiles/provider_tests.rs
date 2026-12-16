//! Providers as members of profiles (spec 083 PR M, revised 2026-12-12): a provider is in one profile
//! and every model it has, a later one too, is in that profile with it; a model has no membership
//! of its own.

use uuid::Uuid;

use super::resolve::{profile_of, rights_of};
use super::subjects::{list_subjects, profile_views, SubjectKind};
use super::test_support::{api_provider as provider, model_of as model, vault};
use super::{store, Subject, STANDARD_PROFILE_ID};
use crate::mcp_server::grants::{OperateLevel, Rights};
use crate::storage::models::upsert_model;
use crate::storage::providers::insert_provider;

fn writing() -> Rights {
    Rights {
        operate: [("chat.write".to_owned(), OperateLevel::Write)]
            .into_iter()
            .collect(),
        ..Rights::default()
    }
}

/// Two providers with a model each, and a profile "Arbeit" with rights.
async fn scene() -> (super::test_support::Vault, Uuid, Uuid, Uuid) {
    let v = vault();
    let (work, private, profile) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    v.db.write(move |tx| {
        insert_provider(tx, &provider(work, "LiteLLM"))?;
        insert_provider(tx, &provider(private, "OpenRouter"))?;
        upsert_model(tx, &model(work, "gpt"))?;
        upsert_model(tx, &model(private, "gpt"))?;
        store::create_profile(tx, profile, "Arbeit")?;
        store::set_rights(tx, profile, &writing())?;
        Ok(())
    })
    .await
    .expect("scene");
    (v, work, private, profile)
}

#[tokio::test]
async fn a_providers_membership_gives_its_models_the_rights_of_the_profile_and_not_the_other_providers(
) {
    let (v, work, private, profile) = scene().await;
    v.db.write(move |tx| store::set_membership(tx, &Subject::Provider(work), profile))
        .await
        .expect("member");
    let of = |provider: Uuid| Subject::Model(format!("{provider}:gpt"));
    let (a, b) = (of(work), of(private));
    let (granted, plain) =
        v.db.read(move |q| Ok((rights_of(q, &a)?, rights_of(q, &b)?)))
            .await
            .expect("rights");
    assert_eq!(
        granted.operate.get("chat.write"),
        Some(&OperateLevel::Write)
    );
    assert_ne!(plain.operate.get("chat.write"), Some(&OperateLevel::Write));
    let (a, b) = (of(work), of(private));
    let names =
        v.db.read(move |q| Ok((profile_of(q, &a)?.1, profile_of(q, &b)?.1)))
            .await
            .expect("names");
    assert_eq!(names.0, "Arbeit");
    assert_eq!(names.1, super::store::STANDARD_NAME);
}

#[tokio::test]
async fn a_model_the_provider_gets_later_is_in_its_profile_without_any_write() {
    let (v, work, _, profile) = scene().await;
    v.db.write(move |tx| store::set_membership(tx, &Subject::Provider(work), profile))
        .await
        .expect("member");
    v.db.write(move |tx| upsert_model(tx, &model(work, "new-model")))
        .await
        .expect("a new model");
    let later = format!("{work}:new-model");
    let rights =
        v.db.read(move |q| rights_of(q, &Subject::Model(later)))
            .await
            .expect("read");
    assert_eq!(rights.operate.get("chat.write"), Some(&OperateLevel::Write));
}

#[tokio::test]
async fn a_row_a_model_had_of_its_own_counts_for_nothing_and_its_provider_decides() {
    let (v, work, _, profile) = scene().await;
    let single = format!("{work}:gpt");
    let key = Subject::Model(single.clone()).key();
    v.db.write(move |tx| {
        // What an earlier version left: the model in a profile of its own.
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES ('old-row', ?1, ?2)",
            haex_crdt::rusqlite::params![key, profile.to_string()],
        )?;
        Ok(())
    })
    .await
    .expect("a model row");
    let rights =
        v.db.read(move |q| rights_of(q, &Subject::Model(single)))
            .await
            .expect("read");
    assert_ne!(
        rights.operate.get("chat.write"),
        Some(&OperateLevel::Write),
        "the model follows its provider, which is in Standard"
    );
}

#[tokio::test]
async fn the_lists_show_a_provider_its_models_through_it_and_count_the_models() {
    let (v, work, _, profile) = scene().await;
    v.db.write(move |tx| store::set_membership(tx, &Subject::Provider(work), profile))
        .await
        .expect("member");
    let subjects = v.db.read(|q| list_subjects(q)).await.expect("subjects");
    let provider_row = subjects
        .iter()
        .find(|s| s.subject == format!("provider:{work}"))
        .expect("the provider is listed");
    assert_eq!(provider_row.kind, SubjectKind::Provider);
    assert_eq!(provider_row.name, "LiteLLM");
    assert_eq!(provider_row.profiles.len(), 1);
    let model_row = subjects
        .iter()
        .find(|s| s.subject == format!("model:{work}:gpt"))
        .expect("its model");
    assert!(model_row.profiles.is_empty(), "no membership of its own");
    assert_eq!(model_row.profile_name, "Arbeit", "its provider's profile");
    assert_eq!(model_row.profile_id, profile.to_string());
    assert_eq!(
        model_row.provider_subject.as_deref(),
        Some(format!("provider:{work}").as_str())
    );
    let views = v.db.read(|q| profile_views(q)).await.expect("views");
    let arbeit = views.iter().find(|p| p.name == "Arbeit").expect("profile");
    assert_eq!(
        arbeit.member_count, 1,
        "the model counts, the provider does not"
    );
}

#[tokio::test]
async fn an_unreadable_provider_membership_gives_its_models_no_right() {
    let (v, work, _, _) = scene().await;
    let provider_subject = format!("provider:{work}");
    v.db.write(move |tx| {
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
            haex_crdt::rusqlite::params![
                "not-the-member-id",
                provider_subject,
                STANDARD_PROFILE_ID.to_string()
            ],
        )?;
        Ok(())
    })
    .await
    .expect("malformed membership");

    let model = format!("{work}:gpt");
    let rights =
        v.db.read(move |q| rights_of(q, &Subject::Model(model)))
            .await
            .expect("read");
    assert_eq!(rights, Rights::default());

    let subjects = v.db.read(|q| list_subjects(q)).await.expect("subjects");
    let model = subjects
        .iter()
        .find(|subject| subject.subject == format!("model:{work}:gpt"))
        .expect("model");
    assert!(model.profiles.is_empty());
    assert_eq!(model.profile_id, STANDARD_PROFILE_ID.to_string());
}

#[tokio::test]
async fn provider_memberships_without_a_provider_or_models_remain_listed_and_removable() {
    let (v, _, _, profile) = scene().await;
    let missing_provider = Uuid::new_v4();
    v.db.write(move |tx| store::set_membership(tx, &Subject::Provider(missing_provider), profile))
        .await
        .expect("membership for provider without a record");

    let subjects = v.db.read(|q| list_subjects(q)).await.expect("subjects");
    let provider = subjects
        .iter()
        .find(|subject| subject.subject == format!("provider:{missing_provider}"))
        .expect("provider membership stays visible without models");
    assert!(provider.missing);
    assert_eq!(provider.profiles.len(), 1);
    assert!(provider.name.contains(&missing_provider.to_string()));
}

#[test]
fn a_provider_subject_has_its_own_key() {
    let id = Uuid::new_v4();
    assert_eq!(Subject::Provider(id).key(), format!("provider:{id}"));
    assert_eq!(
        Subject::parse(&format!("provider:{id}")),
        Some(Subject::Provider(id))
    );
    assert_eq!(Subject::parse("provider:not-a-uuid"), None);
}
