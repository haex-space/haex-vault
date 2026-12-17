//! Tests for the resolver (spec 083 T009, data-model.md "Resolution"): a provider's profile applies to
//! its models, "Standard" to everyone that is in none (an external agent: see
//! `resolve_external_tests.rs`).

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::resolve::{normalized, rights_of};
use super::store;
use super::test_support::{provider_with_models, vault};
use super::{member_id, Subject, STANDARD_PROFILE_ID};
use crate::mcp_server::grants::{default_rights, OperateLevel, Rights};
use crate::storage::providers::{insert_provider, Provider, ProviderCapability, ProviderKind};

fn writing(scope: &str) -> Rights {
    Rights {
        operate: [(scope.to_owned(), OperateLevel::Write)]
            .into_iter()
            .collect(),
        commands: true,
        ..Rights::default()
    }
}

#[tokio::test]
async fn standard_is_the_factory_rights_until_it_is_edited() {
    let v = vault();
    let subject = Subject::Agent(Uuid::new_v4());
    let s = subject.clone();
    let factory = v.db.read(move |q| rights_of(q, &s)).await.expect("read");
    assert_eq!(factory, default_rights());

    v.db.write(|tx| store::set_rights(tx, STANDARD_PROFILE_ID, &writing("chat.write")))
        .await
        .expect("edit Standard");
    let edited =
        v.db.read(move |q| rights_of(q, &subject))
            .await
            .expect("read");
    assert_eq!(normalized(&edited), normalized(&writing("chat.write")));
}

#[tokio::test]
async fn an_edited_standard_with_nothing_granted_gives_nothing() {
    let v = vault();
    v.db.write(|tx| store::set_rights(tx, STANDARD_PROFILE_ID, &Rights::default()))
        .await
        .expect("edit Standard");
    let rights =
        v.db.read(|q| rights_of(q, &Subject::Model("m".to_owned())))
            .await
            .expect("read");
    assert_eq!(rights, Rights::default());
}

#[tokio::test]
async fn a_model_has_the_rights_of_its_providers_profile_and_others_have_those_of_standard() {
    let v = vault();
    let profile = Uuid::new_v4();
    let (member, members) = provider_with_models(&v, "Streng", &["a", "b"]).await;
    let (_, others) = provider_with_models(&v, "Offen", &["c"]).await;
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Streng")?;
        store::set_rights(tx, profile, &Rights::default())?;
        store::set_membership(tx, &Subject::Provider(member), profile)
    })
    .await
    .expect("set up");
    let (a, b, c) = (
        Subject::Model(members[0].clone()),
        Subject::Model(members[1].clone()),
        Subject::Model(others[0].clone()),
    );
    let (a, b, c) =
        v.db.read(move |q| Ok((rights_of(q, &a)?, rights_of(q, &b)?, rights_of(q, &c)?)))
            .await
            .expect("read");
    assert_eq!(a, Rights::default(), "nothing granted in its profile");
    assert_eq!(b, Rights::default(), "every model of the provider");
    assert_eq!(c, default_rights(), "another provider is in Standard");
}

#[tokio::test]
async fn a_model_without_a_record_is_in_standard() {
    let v = vault();
    let (profile, subject) = (Uuid::new_v4(), Subject::Model(Uuid::new_v4().to_string()));
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Streng")?;
        store::set_rights(tx, profile, &Rights::default())
    })
    .await
    .expect("set up");
    let rights =
        v.db.read(move |q| rights_of(q, &subject))
            .await
            .expect("read");
    assert_eq!(rights, default_rights());
}

#[tokio::test]
async fn a_rowless_legacy_codex_model_uses_its_codex_providers_profile() {
    let v = vault();
    let (provider, profile) = (Uuid::new_v4(), Uuid::new_v4());
    v.db.write(move |tx| {
        insert_provider(
            tx,
            &Provider {
                id: provider,
                kind: ProviderKind::CliDelegate,
                adapter: Some("codex".to_owned()),
                name: "Codex".to_owned(),
                base_url: None,
                credentials: None,
                created_at: 1,
                capability: ProviderCapability::Chat,
                enabled: true,
                display_name: None,
            },
        )?;
        store::create_profile(tx, profile, "Streng")?;
        store::set_rights(tx, profile, &writing("chat.write"))?;
        store::set_membership(tx, &Subject::Provider(provider), profile)
    })
    .await
    .expect("a Codex provider and its profile");

    let model = Subject::Model(format!("{provider}:codex"));
    let profile_for_remember = {
        let subject = model.clone();
        v.db.read(move |q| super::resolve::profile_for_remember(q, &subject))
            .await
            .expect("read profile for admission")
    };
    assert_eq!(profile_for_remember, Some(profile));
    let rights =
        v.db.read(move |q| rights_of(q, &model))
            .await
            .expect("read model rights");
    assert_eq!(normalized(&rights), normalized(&writing("chat.write")));
}

#[tokio::test]
async fn a_profile_that_is_gone_means_standard() {
    let v = vault();
    let gone = Uuid::new_v4();
    let (provider, models) = provider_with_models(&v, "Weg", &["m"]).await;
    v.db.write(move |tx| {
        // The member row points at a profile that has no row (deleted elsewhere, not synced yet).
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
            params![
                member_id(&Subject::Provider(provider)),
                Subject::Provider(provider).key(),
                gone.to_string()
            ],
        )?;
        Ok(())
    })
    .await
    .expect("write");
    let rights =
        v.db.read(move |q| rights_of(q, &Subject::Model(models[0].clone())))
            .await
            .expect("read");
    assert_eq!(rights, default_rights());
}

#[tokio::test]
async fn a_member_row_this_build_cannot_read_gives_no_right() {
    let v = vault();
    let profile = Uuid::new_v4();
    let (provider, models) = provider_with_models(&v, "Streng", &["m"]).await;
    let model = Subject::Model(models[0].clone());
    let key = Subject::Provider(provider).key();
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Streng")?;
        store::set_rights(tx, profile, &writing("chat.write"))?;
        // A row of the subject that names no profile and whose id is not the one a membership has.
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES ('x', ?1, 'no-uuid')",
            params![key],
        )?;
        Ok(())
    })
    .await
    .expect("write");
    let rights =
        v.db.read(move |q| rights_of(q, &model))
            .await
            .expect("read");
    assert_eq!(
        rights,
        Rights::default(),
        "never a wider right than the row says"
    );
}

#[tokio::test]
async fn a_readable_and_unreadable_membership_together_fail_closed() {
    let v = vault();
    let profile = Uuid::new_v4();
    let (provider, models) = provider_with_models(&v, "Streng", &["m"]).await;
    let subject = Subject::Provider(provider);
    let key = subject.key();
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Streng")?;
        store::set_rights(tx, profile, &writing("chat.write"))?;
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
            params![member_id(&subject), key, profile.to_string()],
        )?;
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES ('legacy-unreadable', ?1, 'not-a-uuid')",
            params![key],
        )?;
        Ok(())
    })
    .await
    .expect("write mixed membership rows");

    let model = Subject::Model(models[0].clone());
    let rights = {
        let subject = model.clone();
        v.db.read(move |q| rights_of(q, &subject))
            .await
            .expect("read rights")
    };
    assert_eq!(rights, Rights::default());
    let remembered =
        v.db.read(move |q| super::resolve::profile_for_remember(q, &model))
            .await
            .expect("read remember profile");
    assert_eq!(remembered, None);
}

#[tokio::test]
async fn a_membership_id_that_names_another_subject_fails_closed() {
    let v = vault();
    let profile = Uuid::new_v4();
    let (provider, models) = provider_with_models(&v, "Streng", &["m"]).await;
    let model = Subject::Model(models[0].clone());
    let expected_id = member_id(&Subject::Provider(provider));
    let wrong_key = Subject::Provider(Uuid::new_v4()).key();
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Aktiv")?;
        store::set_rights(tx, profile, &writing("chat.write"))?;
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
            params![expected_id, wrong_key, profile.to_string()],
        )?;
        Ok(())
    })
    .await
    .expect("write");
    let rights =
        v.db.read({
            let model = model.clone();
            move |q| rights_of(q, &model)
        })
        .await
        .expect("read");
    assert_eq!(rights, Rights::default());

    v.db.write(move |tx| store::set_membership(tx, &Subject::Provider(provider), profile))
        .await
        .expect("an explicit assignment repairs the stored subject");
    let rights =
        v.db.read(move |q| rights_of(q, &model))
            .await
            .expect("read repaired membership");
    assert_eq!(normalized(&rights), normalized(&writing("chat.write")));
}

#[tokio::test]
async fn rights_rows_this_build_cannot_read_are_skipped() {
    let v = vault();
    let (profile, subject) = (Uuid::new_v4(), Subject::Agent(Uuid::new_v4()));
    let s = subject.clone();
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Neu")?;
        store::set_membership(tx, &s, profile)?;
        for (id, group, key, level) in [
            ("1", "operate", "wm.read", "read"),
            ("2", "from-the-future", "x", "on"),
            ("3", "operate", "wm.layout", "from-the-future"),
            ("4", "operate", "files.shares", "write"),
            ("5", "commands", "shell", "on"),
        ] {
            tx.execute(
                "INSERT INTO haex_agent_profile_grants (id, profile_id, grant_group, grant_key, level, scope_tags) \
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                params![id, profile.to_string(), group, key, level],
            )?;
        }
        Ok(())
    })
    .await
    .expect("write");
    let rights =
        v.db.read(move |q| rights_of(q, &subject))
            .await
            .expect("read");
    assert_eq!(
        rights.operate,
        [("wm.read".to_owned(), OperateLevel::Read)]
            .into_iter()
            .collect(),
        "only the scope and level this build knows"
    );
    assert!(!rights.commands, "a commands row with a key is no right");
}

#[tokio::test]
async fn a_blob_scope_tag_skips_only_its_own_grant_row() {
    let v = vault();
    let (profile, subject) = (Uuid::new_v4(), Subject::Agent(Uuid::new_v4()));
    let s = subject.clone();
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Neu")?;
        store::set_membership(tx, &s, profile)?;
        tx.execute(
            "INSERT INTO haex_agent_profile_grants (id, profile_id, grant_group, grant_key, level, scope_tags) \
             VALUES ('valid', ?1, 'operate', 'chat.read', 'read', NULL)",
            params![profile.to_string()],
        )?;
        tx.execute(
            "INSERT INTO haex_agent_profile_grants (id, profile_id, grant_group, grant_key, level, scope_tags) \
             VALUES ('bad', ?1, 'passwords', '', 'read', x'00')",
            params![profile.to_string()],
        )?;
        Ok(())
    })
    .await
    .expect("write");
    let rights =
        v.db.read(move |q| rights_of(q, &subject))
            .await
            .expect("read");
    assert_eq!(
        rights.operate,
        [("chat.read".to_owned(), OperateLevel::Read)]
            .into_iter()
            .collect()
    );
    assert!(rights.passwords.is_none());
}

#[tokio::test]
async fn how_an_abo_agents_tools_run_is_the_right_of_the_profile_of_its_model() {
    use crate::adapters::cli_delegate::autonomy::{AutonomyMode, DenyCategory};
    use crate::mcp_server::grants::DelegateRights;
    let v = vault();
    let profile = Uuid::new_v4();
    let (member, members) = provider_with_models(&v, "Claude", &["sonnet"]).await;
    let (_, others) = provider_with_models(&v, "Other", &["opus"]).await;
    let strict = Rights {
        delegate: Some(DelegateRights {
            autonomy: AutonomyMode::GatedPermissive,
            deny: [DenyCategory::NetworkAccess].into_iter().collect(),
        }),
        ..Rights::default()
    };
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Streng")?;
        store::set_rights(tx, profile, &strict)?;
        store::set_membership(tx, &Subject::Provider(member), profile)
    })
    .await
    .expect("setup");
    let of = |model: String| {
        let db = v.db.clone();
        async move {
            db.read(move |q| super::resolve::delegate_rights(q, &model))
                .await
                .expect("read")
        }
    };
    let strict = of(members[0].clone()).await;
    assert_eq!(strict.autonomy, AutonomyMode::GatedPermissive);
    assert!(strict.deny.contains(&DenyCategory::NetworkAccess));
    // A model of a provider that is in no profile has the value of Standard: its factory autonomy.
    assert_eq!(of(others[0].clone()).await.autonomy, AutonomyMode::Ungated);

    // A profile without the group asks for every call.
    v.db.write(move |tx| store::set_rights(tx, profile, &Rights::default()))
        .await
        .expect("a profile without the group");
    assert_eq!(of(members[0].clone()).await, DelegateRights::asking());
}
