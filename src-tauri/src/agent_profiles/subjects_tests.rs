//! Tests for the subjects the pages list (spec 083 FR-008, FR-016, T055): the local agent's
//! models, the member counts, and the profile of a model being its provider's (FR-034).

use uuid::Uuid;

use super::subjects::{list_subjects, profile_views, SubjectKind};
use super::test_support::vault;
use super::STANDARD_PROFILE_ID;
use super::{store, Subject};
use crate::providers::local::ensure_local_provider;
use crate::storage::models::{upsert_model, IntegrityStatus, ModelRow, SourceKind};

/// The agents and models of `subjects`: what a member count counts.
fn counted(subjects: &[super::subjects::AgentSubjectView]) -> usize {
    subjects
        .iter()
        .filter(|subject| subject.kind != SubjectKind::Provider)
        .count()
}

fn row(provider: Uuid, id: &str, name: &str, sha: Option<&str>) -> ModelRow {
    ModelRow {
        id: id.to_owned(),
        provider_id: provider,
        name: name.to_owned(),
        context_window: None,
        fetched_at: None,
        tokenizer_repo: None,
        hf_repo: None,
        hf_filename: None,
        hf_revision: None,
        hf_revision_ref: None,
        file_sha256: sha.map(str::to_owned),
        integrity_status: IntegrityStatus::Unknown,
        source_kind: SourceKind::Catalog,
        capabilities: None,
    }
}

#[tokio::test]
async fn every_local_model_is_listed_with_the_profile_of_the_local_provider() {
    let v = vault();
    let profile = Uuid::new_v4();
    v.db.write(move |tx| {
        let provider = ensure_local_provider(tx)?;
        upsert_model(
            tx,
            &row(provider, "installed-model", "Installed", Some("abc")),
        )?;
        upsert_model(tx, &row(provider, "catalog-only", "Catalog only", None))?;
        // A local model is listed by its row, whatever the state of its file on this device.
        upsert_model(tx, &row(provider, "catalog-unused", "Catalog unused", None))?;
        store::create_profile(tx, profile, "Careful")?;
        store::set_membership(tx, &Subject::Provider(provider), profile)
    })
    .await
    .expect("setup");

    let subjects = v.db.read(|q| list_subjects(q)).await.expect("subjects");
    let models: Vec<_> = subjects
        .iter()
        .filter(|subject| subject.kind == SubjectKind::Builtin)
        .collect();
    let names: Vec<&str> = models.iter().map(|subject| subject.name.as_str()).collect();
    assert_eq!(names, ["Catalog only", "Catalog unused", "Installed"]);
    assert!(models
        .iter()
        .all(|subject| !subject.missing && subject.local));
    // No model is a member of its own: each has its provider's profile.
    assert!(models
        .iter()
        .all(|subject| subject.profile_id == profile.to_string() && subject.profiles.is_empty()));

    let views = v.db.read(|q| profile_views(q)).await.expect("views");
    let careful = views
        .iter()
        .find(|view| view.id == profile.to_string())
        .expect("profile");
    assert_eq!(
        careful.member_count, 3,
        "the models count, the provider not"
    );
}

#[tokio::test]
async fn a_provider_profile_applies_to_its_models_and_standard_counts_every_other_subject() {
    let v = vault();
    let (profile, other) = (Uuid::new_v4(), Uuid::new_v4());
    let agent = super::test_support::registered(&v, "codex").await;
    let (work, work_models) =
        super::test_support::provider_with_models(&v, "Work", &["a", "b"]).await;
    let (_, private_models) =
        super::test_support::provider_with_models(&v, "Private", &["c"]).await;
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Sensibel")?;
        store::create_profile(tx, other, "Offen")?;
        store::set_membership(tx, &Subject::Provider(work), profile)?;
        store::set_membership(tx, &Subject::Agent(agent), other)
    })
    .await
    .expect("setup");

    let subjects = v.db.read(|q| list_subjects(q)).await.expect("subjects");
    let find = |key: String| {
        subjects
            .iter()
            .find(|subject| subject.subject == key)
            .expect("listed")
            .clone()
    };
    for model in &work_models {
        let entry = find(Subject::Model(model.clone()).key());
        assert_eq!(entry.profile_id, profile.to_string());
        assert_eq!(entry.profile_name, "Sensibel");
        assert!(entry.profiles.is_empty());
    }
    let private = find(Subject::Model(private_models[0].clone()).key());
    assert_eq!(private.profile_id, STANDARD_PROFILE_ID.to_string());
    assert_eq!(
        find(Subject::Agent(agent).key()).profile_id,
        other.to_string()
    );

    let views = v.db.read(|q| profile_views(q)).await.expect("views");
    let count = |id: Uuid| {
        views
            .iter()
            .find(|view| view.id == id.to_string())
            .map(|view| view.member_count)
    };
    assert_eq!(count(profile), Some(2), "the two models of the provider");
    assert_eq!(count(other), Some(1), "the agent");
    assert_eq!(
        count(STANDARD_PROFILE_ID),
        Some(u32::try_from(counted(&subjects) - 3).expect("small")),
        "every agent and model that is in no profile (a provider is no one to count)"
    );
}

#[tokio::test]
async fn a_provider_model_names_its_provider_and_a_local_model_does_not() {
    use crate::storage::providers::{insert_provider, Provider, ProviderCapability, ProviderKind};
    let v = vault();
    let provider_id = Uuid::new_v4();
    v.db.write(move |tx| {
        let local = ensure_local_provider(tx)?;
        upsert_model(tx, &row(local, "local-model", "Local", Some("abc")))?;
        insert_provider(
            tx,
            &Provider {
                id: provider_id,
                kind: ProviderKind::CliDelegate,
                adapter: Some("claude".to_owned()),
                name: "Claude Code".to_owned(),
                base_url: None,
                credentials: Some(vec![1]),
                created_at: 1,
                capability: ProviderCapability::Chat,
                enabled: true,
                display_name: None,
            },
        )?;
        upsert_model(
            tx,
            &row(provider_id, &format!("{provider_id}:opus"), "Opus", None),
        )?;
        Ok(())
    })
    .await
    .expect("setup");
    let subjects = v.db.read(|q| list_subjects(q)).await.expect("subjects");
    let provider_of = |name: &str| {
        subjects
            .iter()
            .find(|subject| subject.name.starts_with(name))
            .map(|subject| subject.provider.clone())
    };
    assert_eq!(provider_of("Opus"), Some(Some("Claude Code".to_owned())));
    assert_eq!(provider_of("Local"), Some(None));
}

#[tokio::test]
async fn an_external_agent_is_listed_in_its_one_profile() {
    let v = vault();
    let (open, strict, agent) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        super::test_support::registered(&v, "codex").await,
    );
    let subject = Subject::Agent(agent);
    let s = subject.clone();
    v.db.write(move |tx| {
        store::create_profile(tx, open, "Offen")?;
        store::create_profile(tx, strict, "Streng")?;
        store::set_membership(tx, &s, open)
    })
    .await
    .expect("setup");
    let listed = || async {
        v.db.read(|q| list_subjects(q))
            .await
            .expect("subjects")
            .into_iter()
            .find(|entry| entry.subject == Subject::Agent(agent).key())
            .expect("agent")
    };

    let entry = listed().await;
    assert_eq!(entry.profile_id, open.to_string());

    // A second row, which only an old version leaves, puts it into "Standard" as the resolver does,
    // whichever profile that row names; the next write leaves one row again.
    let s = subject.clone();
    v.db.write(move |tx| {
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
            haex_crdt::rusqlite::params![
                super::scoped_member_id(&s, strict),
                s.key(),
                strict.to_string()
            ],
        )?;
        Ok(())
    })
    .await
    .expect("second row");
    let entry = listed().await;
    assert_eq!(entry.profile_id, STANDARD_PROFILE_ID.to_string());
    assert!(entry.profiles.is_empty());

    let s = subject.clone();
    v.db.write(move |tx| store::set_membership(tx, &s, strict))
        .await
        .expect("choose");
    let entry = listed().await;
    assert_eq!(entry.profile_id, strict.to_string());
    assert_eq!(entry.profiles.len(), 1);
}
