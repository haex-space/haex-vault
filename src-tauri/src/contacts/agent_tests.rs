//! The built-in agent's way into the address book (spec 051 US6, T079, T080): its grants from the
//! group `contacts` of the agent profile that applies (spec 083 FR-032), the question when none
//! covers a call, what is kept of an answer, and that a refusal looks like a missing contact.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use crate::contacts::model::{ContactInput, Head, ValueInput, ValueUpsert, ValuesPatch};
use crate::contacts::phone::test_rig::Rig;
use crate::contacts::phone::test_support::{name, phone, GOOGLE};
use crate::contacts::phone::Mode;
use crate::contacts::service::test_support::{test_vault, TestVault};
use crate::files::agent::prompt::{
    FilesAgentAnswer, FilesAgentPermissionRequest, FilesAgentQuestionKind,
};

#[path = "agent_contact_view_tests.rs"]
mod contact_view;
#[path = "agent_grants_tests.rs"]
mod grants;
#[path = "agent_profile_tests.rs"]
mod profile;

fn rows(list: &[(&str, AgentFileStatus)]) -> Vec<(String, AgentFileStatus)> {
    list.iter()
        .map(|(target, status)| ((*target).to_owned(), *status))
        .collect()
}

use AgentFileStatus::{Denied, Read, ReadWrite};

/// A prompt whose window records each question and answers it with `answer`; `None` is no window.
fn window(
    answer: Option<FilesAgentAnswer>,
) -> (
    PermissionPrompt,
    Arc<Mutex<Vec<FilesAgentPermissionRequest>>>,
) {
    let prompt = PermissionPrompt::with_timeout(Duration::from_secs(5));
    let asked = Arc::new(Mutex::new(Vec::new()));
    if let Some(answer) = answer {
        let (seen, answering) = (asked.clone(), prompt.clone());
        prompt.set_emitter(Arc::new(move |request| {
            seen.lock().unwrap().push(request.clone());
            let (answering, id) = (answering.clone(), request.request_id.clone());
            tokio::spawn(async move {
                answering.answer(&id, answer);
            });
            true
        }));
    }
    (prompt, asked)
}

fn once(choice: FilesAgentChoice) -> Option<FilesAgentAnswer> {
    Some(FilesAgentAnswer::plain(choice))
}

fn always(choice: FilesAgentChoice) -> Option<FilesAgentAnswer> {
    Some(FilesAgentAnswer {
        choice,
        remember: true,
        also_cloud: false,
    })
}

fn person(given: &str, groups: Vec<String>) -> ContactInput {
    ContactInput {
        head: Head {
            given_name: Some(given.to_owned()),
            ..Head::default()
        },
        values: vec![ValueInput {
            kind: "phone".to_owned(),
            label: "mobile".to_owned(),
            value: "0170 1111".to_owned(),
        }],
        groups,
        targets: vec![],
    }
}

async fn with_ben(vault: &TestVault) -> String {
    vault
        .service
        .create(&Caller::User, &[], person("Ben", vec![]))
        .await
        .unwrap()
        .id
}

/// What "Standard" holds for the contacts, where the built-in agent outside a turn is judged.
fn stored(vault: &TestVault) -> Vec<(String, AgentFileStatus)> {
    vault
        .db
        .read_blocking(|q| {
            Ok(crate::agent_profiles::local::rights_for(q, None)?
                .contacts
                .rows())
        })
        .unwrap()
}

/// Sets the contacts group of "Standard" as the user would in the profile.
fn grant(vault: &TestVault, change: impl FnOnce(&mut ContactsRights) + Send + 'static) {
    vault
        .db
        .write_blocking(move |tx| {
            let mut rights = crate::agent_profiles::resolve::standard_rights(tx)?;
            change(&mut rights.contacts);
            crate::agent_profiles::store::set_rights(
                tx,
                crate::agent_profiles::STANDARD_PROFILE_ID,
                &rights,
            )
        })
        .unwrap();
}

fn agent(vault: &TestVault, prompt: PermissionPrompt) -> ContactsAgent {
    ContactsAgent::builtin(vault.db.clone(), prompt)
}

fn renumber(value_id: &str) -> ContactPatch {
    ContactPatch {
        values: Some(ValuesPatch {
            upsert: vec![ValueUpsert {
                id: Some(value_id.to_owned()),
                kind: "phone".to_owned(),
                label: "mobile".to_owned(),
                value: "0170 2222".to_owned(),
                position: None,
            }],
            remove: vec![],
        }),
        ..ContactPatch::default()
    }
}

/// A registered agent that is the only member of an active profile, in a vault of its own.
async fn member_of_active_profile() -> (
    crate::agent_profiles::test_support::Vault,
    uuid::Uuid,
    uuid::Uuid,
) {
    use crate::agent_profiles::{store, test_support, Subject};
    let v = test_support::vault();
    let agent = test_support::registered(&v, "agent-a").await;
    let profile = uuid::Uuid::new_v4();
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Mit Kontakten")?;
        store::add_member(tx, &Subject::Agent(agent), profile)?;
        store::set_active(tx, profile)?;
        Ok(())
    })
    .await
    .expect("profile");
    (v, agent, profile)
}

async fn contacts_of_profile(
    v: &crate::agent_profiles::test_support::Vault,
    profile: uuid::Uuid,
) -> ContactsRights {
    v.db.read(move |q| Ok(crate::agent_profiles::resolve::profile_rights(q, profile)?.contacts))
        .await
        .expect("rights")
}
