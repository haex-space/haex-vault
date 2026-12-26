//! What a plain yes or no does for each kind of parked question: the same as the click.

use serde_json::json;
use uuid::Uuid;

use super::{Asker, Consent, ConsentKind, Effect, Lasts, Missing, Parked, Yes};
use crate::agent_browser::prompts::{
    BrowserDecision, BrowserEntryChoice, BrowserPromptKind, BrowserQuestion,
};
use crate::browser_bridge::declaration::BridgeAccess;
use crate::browser_bridge::prompts::{
    ApprovalQuestion, BridgeAnswer, BridgeClientRef, BridgeDeclaredGrant, BridgeQuestion,
    PresenceCeremony, PresenceChoice, PresenceQuestion, WriteQuestion,
};
use crate::chat::tools::agent_task;
use crate::files::access::Locality;
use crate::files::agent::prompt::{
    FilesAgentChoice, FilesAgentFolderQuestion, FilesAgentPermissionRequest,
    FilesAgentQuestionKind, FilesAgentWant,
};
use crate::files::agent::share_confirm::{FileShareConfirmGrant, FileShareConfirmRequest};
use crate::files::share::FileShareLevel;
use crate::mcp_server::grants::Rights;
use crate::mcp_server::prompts::{
    CallDecision, CallEffect, CallQuestion, CallTitles, RegistrationQuestion,
};
use crate::mcp_server::registry::Transport;

fn consent<A, Q: Parked<A>>(question: &Q) -> Consent<A> {
    question.consent().expect("a question to the user")
}

fn missing<A>(consent: &Consent<A>) -> Option<Missing> {
    match consent.yes {
        Yes::Answer(_) => None,
        Yes::Needs(missing) => Some(missing),
    }
}

fn fill(entries: usize) -> BrowserQuestion {
    let entry = |n: usize| BrowserEntryChoice {
        id: format!("e{n}"),
        title: format!("Login {n}"),
    };
    BrowserQuestion {
        kind: BrowserPromptKind::Fill,
        agent: "Agent".into(),
        site: Some("example.org".into()),
        tool: None,
        label: None,
        fields: Vec::new(),
        reason: None,
        bytes: None,
        entries: (1..=entries).map(entry).collect(),
        profile: None,
        mapping: Vec::new(),
        grants_site: false,
    }
}

#[test]
fn a_fill_with_several_logins_needs_the_choice() {
    let one = consent(&fill(1));
    assert_eq!(one.facts.target.as_deref(), Some("example.org"));
    assert_eq!(one.facts.effect, Effect::ForGood);
    assert_eq!(one.no.decision, BrowserDecision::Deny);
    let Yes::Answer(yes) = &one.yes else {
        panic!("one login needs no choice");
    };
    assert_eq!(yes.decision, BrowserDecision::Allow);
    assert_eq!(yes.remember, None, "a plain yes remembers nothing");
    assert_eq!(missing(&consent(&fill(2))), Some(Missing::Choice));
}

fn client() -> BridgeClientRef {
    BridgeClientRef {
        client_id: "c".into(),
        client_name: "Browser".into(),
        origin: "o".into(),
    }
}

#[test]
fn a_client_gets_what_it_declared_and_no_more() {
    let approval = |access, tags: Option<&str>| {
        let scope_tags = tags.map(|tag| vec![tag.to_owned()]);
        consent(&BridgeQuestion::Approval(ApprovalQuestion {
            client: client(),
            declared: BridgeDeclaredGrant { access, scope_tags },
            declares_write: access == BridgeAccess::ReadWrite,
        }))
    };
    let read = approval(BridgeAccess::Read, Some("work"));
    assert_eq!(read.facts.asker, Asker::Claimed("Browser".into()));
    assert_eq!(read.facts.target.as_deref(), Some("work"));
    assert!(!read.facts.writes);
    let Yes::Answer(BridgeAnswer::Approval(answer)) = read.yes else {
        panic!("reading needs no tag");
    };
    assert!(answer.allow && !answer.remember);
    assert_eq!(answer.access, Some(BridgeAccess::Read));
    assert_eq!(answer.scope_tags, Some(vec!["work".to_owned()]));
    let write = approval(BridgeAccess::ReadWrite, Some("work"));
    assert_eq!(missing(&write), Some(Missing::Tag));
    assert!(write.facts.writes);
    assert_eq!(missing(&approval(BridgeAccess::ReadWrite, None)), None);
    let BridgeAnswer::Approval(no) = write.no else {
        panic!("another kind of answer");
    };
    assert!(!no.allow && !no.remember);

    let entry = BridgeQuestion::Write(WriteQuestion {
        client: client(),
        method: "create-item".into(),
        scope_tags: None,
        needs_default_tag: true,
    });
    assert_eq!(missing(&consent(&entry)), Some(Missing::Tag));
}

#[test]
fn a_passkey_needs_the_choice_and_the_password_where_it_is_asked() {
    let ask = |require_uv, choices| {
        consent(&BridgeQuestion::Presence(PresenceQuestion {
            client: client(),
            ceremony: PresenceCeremony::Create,
            rp_id: "example.org".into(),
            rp_name: None,
            origin: "https://example.org".into(),
            user_name: None,
            require_uv,
            choices,
            challenge_hash: String::new(),
        }))
    };
    let new = || PresenceChoice::NewEntry;
    let one = ask(false, vec![new()]);
    assert_eq!(one.facts.kind, ConsentKind::PasskeyCreate);
    let Yes::Answer(BridgeAnswer::Presence(answer)) = one.yes else {
        panic!("one choice is clear");
    };
    assert!(answer.confirm && answer.choice == Some(new()));
    assert_eq!(
        missing(&ask(false, vec![new(), new()])),
        Some(Missing::Choice)
    );
    assert_eq!(missing(&ask(false, Vec::new())), Some(Missing::Choice));
    assert_eq!(missing(&ask(true, vec![new()])), Some(Missing::Passphrase));
}

#[test]
fn a_write_to_the_memory_can_be_answered_with_a_plain_yes() {
    let call = |memory_page, secret, effect| {
        consent(&CallQuestion {
            agent_id: Uuid::nil().to_string(),
            client_name: "Agent".into(),
            action_id: "a.b".into(),
            titles: CallTitles {
                de: "Tun".into(),
                en: "Do".into(),
            },
            effect,
            target: None,
            input: json!({}),
            secret,
            delegate_thread_id: None,
            memory_page,
        })
    };
    // `null` is a new page.
    let memory = call(Some(json!(null)), false, CallEffect::Write);
    assert_eq!(memory.facts.kind, ConsentKind::MemoryWrite);
    assert_eq!(memory.yes, Yes::Answer(CallDecision::Allow));
    assert_eq!(memory.no, CallDecision::Deny);
    let write = call(None, false, CallEffect::Write);
    assert_eq!(write.facts.kind, ConsentKind::AgentCall);
    assert_eq!(write.facts.effect, Effect::Reversible);
    for for_good in [
        call(None, true, CallEffect::Read),
        call(None, false, CallEffect::Destructive),
    ] {
        assert_eq!(for_good.facts.effect, Effect::ForGood);
    }
}

#[test]
fn a_storage_is_allowed_for_what_was_asked() {
    let ask = |wants, folder| {
        consent(&FilesAgentPermissionRequest {
            request_id: String::new(),
            agent_id: "agent".into(),
            kind: FilesAgentQuestionKind::Storage,
            storage_id: "s".into(),
            storage_name: "Backup".into(),
            wants,
            folder,
        })
    };
    let storage = ask(FilesAgentWant::Read, None);
    assert_eq!(storage.facts.lasts, Lasts::Always);
    assert_eq!(storage.facts.target.as_deref(), Some("Backup"));
    let Yes::Answer(answer) = storage.yes else {
        panic!("a yes is enough");
    };
    assert_eq!(answer.choice, FilesAgentChoice::Read);

    let folder = FilesAgentFolderQuestion {
        name: "Taxes".into(),
        model: "Cloud model".into(),
        cloud: true,
    };
    let folder = ask(FilesAgentWant::ReadWrite, Some(folder));
    assert_eq!(folder.facts.kind, ConsentKind::FolderAccess);
    assert_eq!(folder.facts.effect, Effect::ForGood);
    assert_eq!(folder.facts.to, ["Cloud model"]);
    assert!(folder.facts.writes && !storage.facts.writes);
    let Yes::Answer(answer) = folder.yes else {
        panic!("a yes is enough");
    };
    assert!(!answer.remember && !answer.also_cloud);
    assert_eq!(folder.facts.lasts, Lasts::Once, "no task is running");
}

#[tokio::test]
async fn a_folder_is_allowed_for_the_running_task() {
    let folder = FilesAgentFolderQuestion {
        name: "Taxes".into(),
        model: "Local model".into(),
        cloud: false,
    };
    let question = FilesAgentPermissionRequest {
        request_id: String::new(),
        agent_id: "agent".into(),
        kind: FilesAgentQuestionKind::Storage,
        storage_id: "s".into(),
        storage_name: "Backup".into(),
        wants: FilesAgentWant::Read,
        folder: Some(folder),
    };
    let facts =
        agent_task::with_origin(None, Locality::Local, async { consent(&question).facts }).await;
    assert_eq!(facts.lasts, Lasts::Task);
    assert_eq!(facts.effect, Effect::Reversible);
}

#[test]
fn write_access_to_a_storage_or_the_contacts_is_for_good() {
    for kind in [
        FilesAgentQuestionKind::Storage,
        FilesAgentQuestionKind::Contacts,
    ] {
        let effect = |wants| {
            let question = FilesAgentPermissionRequest {
                request_id: String::new(),
                agent_id: "agent".into(),
                kind,
                storage_id: String::new(),
                storage_name: String::new(),
                wants,
                folder: None,
            };
            consent(&question).facts.effect
        };
        assert_eq!(effect(FilesAgentWant::Read), Effect::Reversible);
        assert_eq!(effect(FilesAgentWant::ReadWrite), Effect::ForGood);
    }
}

#[test]
fn an_allowed_website_is_allowed_for_the_session_and_may_be_operated() {
    let ask = |kind, site: &str, grants_site| {
        let mut question = fill(0);
        question.kind = kind;
        question.site = Some(site.to_owned());
        question.grants_site = grants_site;
        let facts = consent(&question).facts;
        (facts.lasts, facts.writes)
    };
    let (https, http) = ("https://example.org", "http://example.org");
    let site = BrowserPromptKind::Site;
    assert_eq!(ask(site, https, false), (Lasts::Session, true));
    assert_eq!(ask(site, http, false), (Lasts::Session, false));
    let tab = BrowserPromptKind::NewTab;
    assert_eq!(ask(tab, https, true), (Lasts::Session, true));
    assert_eq!(ask(tab, http, true), (Lasts::Session, false));
    assert_eq!(ask(tab, https, false), (Lasts::Once, false));
}

#[test]
fn a_bridge_write_holds_for_the_session_and_a_registration_is_for_good() {
    let write = consent(&BridgeQuestion::Write(WriteQuestion {
        client: client(),
        method: "bookmarks-delete".into(),
        scope_tags: None,
        needs_default_tag: false,
    }))
    .facts;
    assert_eq!(
        (write.lasts, write.writes, write.effect),
        (Lasts::Session, true, Effect::ForGood)
    );
    let registration = consent(&RegistrationQuestion {
        slug: "agent".into(),
        client_name: "Agent".into(),
        client_version: None,
        transport: Transport::Http,
        rights: Rights::default(),
        profiles: Vec::new(),
        profile_id: Uuid::nil().to_string(),
    });
    assert_eq!(registration.facts.effect, Effect::ForGood);
}

#[test]
fn a_share_names_everyone_who_gets_it_and_says_if_one_may_change_it() {
    let grant = |name: &str, level| FileShareConfirmGrant {
        contact_name: name.into(),
        level,
    };
    let share = consent(&FileShareConfirmRequest {
        request_id: String::new(),
        agent_id: "agent".into(),
        new_share: true,
        share_name: "Photos".into(),
        path: String::new(),
        device_name: None,
        grants: vec![
            grant("Ada", FileShareLevel::Read),
            grant("Ben", FileShareLevel::ReadWrite),
        ],
    });
    assert_eq!(share.facts.to, ["Ada", "Ben"]);
    assert!(share.facts.writes);
    assert_eq!(share.yes, Yes::Answer(true));
    assert!(!share.no);
}
