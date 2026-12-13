//! That an always-allow answer is written into the agent's profile and how a changed profile affects answers.

use super::*;

#[tokio::test]
async fn always_allow_of_an_agent_is_written_into_its_profile_not_into_standard() {
    let (v, agent, profile) = member_of_active_profile().await;
    ContactsService::new(v.db.clone())
        .create(&Caller::User, &[], person("Ben", vec![]))
        .await
        .unwrap();
    let (prompt, asked) = window(always(FilesAgentChoice::Read));
    let reader = ContactsAgent::external(v.db.clone(), prompt, &agent.to_string(), v.device)
        .expect("a registered agent");
    let found = reader
        .search("ben", None, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert_eq!(
        contacts_of_profile(&v, profile).await.all,
        Some(AccessLevel::Read)
    );
    let standard = contacts_of_profile(&v, crate::agent_profiles::STANDARD_PROFILE_ID).await;
    assert!(standard.is_empty(), "Standard stays as it was");
    // The profile now answers: no second question.
    reader
        .search("ben", None, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn an_answer_given_after_the_profile_changed_holds_for_the_call_only() {
    use crate::agent_profiles::{store, Subject, STANDARD_PROFILE_ID};
    let (v, agent, profile) = member_of_active_profile().await;
    ContactsService::new(v.db.clone())
        .create(&Caller::User, &[], person("Ben", vec![]))
        .await
        .unwrap();
    // The user moves the agent to another profile while the question is open, then answers. (The
    // active profile is not the agent's own, so switching it would change nothing for the agent.)
    let prompt = PermissionPrompt::with_timeout(Duration::from_secs(5));
    let (db, answering) = (v.db.clone(), prompt.clone());
    prompt.set_emitter(Arc::new(move |request| {
        let (db, answering, id) = (db.clone(), answering.clone(), request.request_id.clone());
        tokio::spawn(async move {
            db.write(move |tx| {
                store::set_agent_profile(tx, &Subject::Agent(agent), STANDARD_PROFILE_ID)
            })
            .await
            .unwrap();
            answering.answer(
                &id,
                FilesAgentAnswer {
                    choice: FilesAgentChoice::Read,
                    remember: true,
                    also_cloud: false,
                },
            );
        });
        true
    }));
    let reader = ContactsAgent::external(v.db.clone(), prompt, &agent.to_string(), v.device)
        .expect("a registered agent");
    let found = reader
        .search("ben", None, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(found.len(), 1, "the answer holds for this call");
    assert!(contacts_of_profile(&v, profile).await.is_empty());
    assert!(contacts_of_profile(&v, STANDARD_PROFILE_ID)
        .await
        .is_empty());
}

#[test]
fn an_id_that_is_no_agent_has_no_contacts() {
    let vault = test_vault();
    let (prompt, _) = window(None);
    assert!(
        ContactsAgent::external(vault.db.clone(), prompt, "not-an-agent", uuid::Uuid::nil())
            .is_none()
    );
}
