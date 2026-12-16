//! A model is in the profile of its provider (spec 083 FR-034), wherever a model's profile is read:
//! a remembered answer is written into it (FR-015), the chat notice names it (FR-026), and the pass
//! of an Abo-Agent's start resolves to it (FR-027, FR-028). One test per place.

use uuid::Uuid;

use super::remember::{change_browser_of, profile_to_remember};
use super::resolve::profile_of;
use super::test_support::{provider_with_models, vault};
use super::{store, Subject, STANDARD_PROFILE_ID};
use crate::mcp_server::grants::{BrowserRights, OperateLevel, Rights};

fn browsing() -> Rights {
    Rights {
        browser: Some(BrowserRights::default()),
        ..Rights::default()
    }
}

/// A provider with one model in a profile named "Arbeit" that has the rights `rights`, and another
/// provider with one model that is in no profile; returns the profile and both models.
async fn scene(v: &super::test_support::Vault, rights: Rights) -> (Uuid, String, String) {
    let profile = Uuid::new_v4();
    let (member, members) = provider_with_models(v, "Mitglied", &["gpt"]).await;
    let (_, others) = provider_with_models(v, "Anderer", &["gpt"]).await;
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Arbeit")?;
        store::set_rights(tx, profile, &rights)?;
        store::set_membership(tx, &Subject::Provider(member), profile)
    })
    .await
    .expect("scene");
    (profile, members[0].clone(), others[0].clone())
}

#[tokio::test]
async fn a_remembered_answer_of_a_model_is_written_into_its_providers_profile() {
    let v = vault();
    let (profile, member, other) = scene(&v, browsing()).await;
    let site = crate::agent_browser::sites::Site::parse("https://shop.example.de").expect("site");

    let (m, o) = (Subject::Model(member.clone()), Subject::Model(other));
    let (to_member, to_other) =
        v.db.read(move |q| {
            Ok((
                profile_to_remember(q, Some(&m))?,
                profile_to_remember(q, Some(&o))?,
            ))
        })
        .await
        .expect("read");
    assert_eq!(to_member, profile, "its provider's profile");
    assert_eq!(
        to_other, STANDARD_PROFILE_ID,
        "a provider in no profile: Standard"
    );

    let (subject, remembered) = (Subject::Model(member), site.clone());
    v.db.write(move |tx| {
        change_browser_of(tx, Some(&subject), |browser| {
            browser.sites.insert(
                remembered,
                crate::mcp_server::grants::SiteGrant {
                    level: crate::mcp_server::grants::SiteLevel::Operate,
                    fill_remembered: false,
                },
            );
            true
        })
    })
    .await
    .expect("remember");
    let rights =
        v.db.read(move |q| super::resolve::profile_rights(q, profile))
            .await
            .expect("read");
    assert!(rights.browser.expect("browser").sites.contains_key(&site));
}

#[tokio::test]
async fn the_chat_notice_names_the_profile_of_the_models_provider() {
    let v = vault();
    let (profile, member, other) = scene(&v, Rights::default()).await;
    let (m, o) = (Subject::Model(member), Subject::Model(other));
    let (named, plain) =
        v.db.read(move |q| Ok((profile_of(q, &m)?, profile_of(q, &o)?)))
            .await
            .expect("read");
    assert_eq!(named, (profile, "Arbeit".to_owned()));
    assert_eq!(plain.0, STANDARD_PROFILE_ID);
}

#[tokio::test]
async fn the_pass_of_an_abo_agents_start_has_the_rights_of_its_models_providers_profile() {
    use crate::mcp_server::delegates::{DelegateHub, DelegatePass};
    use crate::mcp_server::registry::{self, AgentKind, AgentMode};
    let v = vault();
    let writing = Rights {
        operate: [("chat.write".to_owned(), OperateLevel::Write)]
            .into_iter()
            .collect(),
        ..Rights::default()
    };
    let (_, member, other) = scene(&v, writing).await;
    let (device, kind) = (v.device, AgentKind::ClaudeCodeDelegate);
    let hub = DelegateHub::default();
    let mut guards = Vec::new();
    let mut rights_of_start = Vec::new();
    for model in [member, other] {
        let m = model.clone();
        let agent =
            v.db.write(move |tx| {
                registry::register_delegate_for_model(
                    tx,
                    registry::DelegateModelRegistration {
                        device,
                        kind,
                        model: m,
                        client_name: "Claude Code",
                        profile: STANDARD_PROFILE_ID,
                        mode: AgentMode::Manual,
                        now: 1,
                    },
                )
            })
            .await
            .expect("registered")
            .id;
        let (_, guard) = hub
            .issue(DelegatePass {
                kind,
                agent,
                thread: None,
                model,
            })
            .expect("a pass");
        guards.push(guard);
        rights_of_start.push(
            v.db.read(move |q| registry::load_rights(q, device, agent))
                .await
                .expect("rights"),
        );
    }
    assert_eq!(
        rights_of_start[0].operate.get("chat.write"),
        Some(&OperateLevel::Write),
        "the model of the provider in the profile"
    );
    assert_ne!(
        rights_of_start[1].operate.get("chat.write"),
        Some(&OperateLevel::Write),
        "the model of a provider in no profile has the rights of Standard"
    );
}
