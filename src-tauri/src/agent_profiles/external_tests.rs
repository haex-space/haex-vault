//! Tests for the update to one profile per external agent (spec 083 FR-006, revised 2026-12-10):
//! the profile that applied stays, the other memberships go, no agent's rights change.

use uuid::Uuid;

use super::external::collapse_memberships;
use super::resolve::rights_of;
use super::test_support::{registered, vault, Vault};
use super::{store, Subject, STANDARD_PROFILE_ID};
use crate::mcp_server::grants::Rights;

async fn profile(v: &Vault, name: &'static str) -> Uuid {
    let id = Uuid::new_v4();
    v.db.write(move |tx| {
        store::create_profile(tx, id, name)?;
        store::set_rights(tx, id, &Rights::default())
    })
    .await
    .expect("profile");
    id
}

async fn profiles_of(v: &Vault, agent: Uuid) -> Vec<Uuid> {
    let mut profiles =
        v.db.read(move |q| store::memberships(q, &Subject::Agent(agent)))
            .await
            .expect("read")
            .profiles;
    profiles.sort();
    profiles
}

#[tokio::test]
async fn an_agent_in_several_profiles_keeps_the_active_one() {
    let v = vault();
    let (agent, one, two) = (
        registered(&v, "agent").await,
        profile(&v, "Eins").await,
        profile(&v, "Zwei").await,
    );
    v.db.write(move |tx| {
        let subject = Subject::Agent(agent);
        store::add_member(tx, &subject, one)?;
        store::add_member(tx, &subject, two)?;
        store::set_active(tx, two)
    })
    .await
    .expect("set up");
    assert_eq!(v.db.write(collapse_memberships).await.expect("collapse"), 1);
    assert_eq!(profiles_of(&v, agent).await, vec![two]);
}

#[tokio::test]
async fn an_agent_that_was_in_standard_in_effect_ends_in_standard() {
    let v = vault();
    let (agent, one, two, active) = (
        registered(&v, "agent").await,
        profile(&v, "Eins").await,
        profile(&v, "Zwei").await,
        profile(&v, "Aktiv").await,
    );
    v.db.write(move |tx| {
        let subject = Subject::Agent(agent);
        store::add_member(tx, &subject, one)?;
        store::add_member(tx, &subject, two)?;
        // Not a member of the active profile: the rights of Standard applied.
        store::set_active(tx, active)
    })
    .await
    .expect("set up");
    v.db.write(collapse_memberships).await.expect("collapse");
    assert!(profiles_of(&v, agent).await.is_empty());
    let after =
        v.db.read(move |q| rights_of(q, &Subject::Agent(agent)))
            .await
            .expect("read");
    assert_eq!(
        after,
        crate::mcp_server::grants::default_rights(),
        "the rights of Standard applied before, and still do"
    );
}

#[tokio::test]
async fn an_agent_with_one_profile_and_a_second_run_are_left_alone() {
    let v = vault();
    let (agent, one) = (registered(&v, "agent").await, profile(&v, "Eins").await);
    v.db.write(move |tx| store::add_member(tx, &Subject::Agent(agent), one))
        .await
        .expect("set up");
    assert_eq!(v.db.write(collapse_memberships).await.expect("collapse"), 0);
    assert_eq!(profiles_of(&v, agent).await, vec![one]);
}

#[tokio::test]
async fn nothing_is_collapsed_while_the_active_value_cannot_be_read() {
    let v = vault();
    let (agent, one, two) = (
        registered(&v, "agent").await,
        profile(&v, "Eins").await,
        profile(&v, "Zwei").await,
    );
    v.db.write(move |tx| {
        let subject = Subject::Agent(agent);
        store::add_member(tx, &subject, one)?;
        store::add_member(tx, &subject, two)?;
        crate::storage::preferences::insert_or_update(
            tx,
            crate::storage::preferences::PrefScope::Vault,
            store::ACTIVE_KEY,
            "from-the-future",
        )
    })
    .await
    .expect("set up");
    assert_eq!(v.db.write(collapse_memberships).await.expect("collapse"), 0);
    assert_eq!(profiles_of(&v, agent).await.len(), 2);
}

#[tokio::test]
async fn choosing_a_profile_replaces_the_former_and_keeps_a_row_it_has() {
    let v = vault();
    let (agent, one, two) = (
        registered(&v, "agent").await,
        profile(&v, "Eins").await,
        profile(&v, "Zwei").await,
    );
    let subject = Subject::Agent(agent);
    let s = subject.clone();
    v.db.write(move |tx| store::set_agent_profile(tx, &s, one))
        .await
        .expect("one");
    assert_eq!(profiles_of(&v, agent).await, vec![one]);
    let s = subject.clone();
    v.db.write(move |tx| store::set_agent_profile(tx, &s, two))
        .await
        .expect("two");
    assert_eq!(profiles_of(&v, agent).await, vec![two]);
    let s = subject.clone();
    v.db.write(move |tx| store::set_agent_profile(tx, &s, STANDARD_PROFILE_ID))
        .await
        .expect("standard");
    assert!(profiles_of(&v, agent).await.is_empty());
}
