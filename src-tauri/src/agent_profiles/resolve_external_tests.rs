//! Tests for the resolver of an external agent (spec 083 FR-006, revised 2026-12-10): it is judged by
//! its one profile alone, whichever profile is active.

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::resolve::{normalized, rights_of};
use super::store;
use super::test_support::vault;
use super::{Subject, STANDARD_PROFILE_ID};
use crate::mcp_server::grants::{default_rights, OperateLevel, Rights};

fn writing(scope: &str) -> Rights {
    Rights {
        operate: [(scope.to_owned(), OperateLevel::Write)]
            .into_iter()
            .collect(),
        commands: true,
        ..Rights::default()
    }
}

fn agent() -> Subject {
    Subject::Agent(Uuid::new_v4())
}

#[tokio::test]
async fn an_external_agent_has_the_rights_of_its_profile_whichever_profile_is_active() {
    let v = vault();
    let (open, strict, subject) = (Uuid::new_v4(), Uuid::new_v4(), agent());
    let s = subject.clone();
    v.db.write(move |tx| {
        store::create_profile(tx, open, "Offen")?;
        store::set_rights(tx, open, &writing("chat.write"))?;
        store::create_profile(tx, strict, "Streng")?;
        store::set_rights(tx, strict, &Rights::default())?;
        store::set_agent_profile(tx, &s, open)
    })
    .await
    .expect("set up");
    for active in [STANDARD_PROFILE_ID, strict, open] {
        v.db.write(move |tx| store::set_active(tx, active))
            .await
            .expect("activate");
        let s = subject.clone();
        let rights = v.db.read(move |q| rights_of(q, &s)).await.expect("read");
        assert_eq!(
            normalized(&rights),
            normalized(&writing("chat.write")),
            "the active profile does not matter"
        );
    }
}

#[tokio::test]
async fn an_external_agent_in_no_profile_has_standard_while_another_profile_is_active() {
    let v = vault();
    let (strict, subject) = (Uuid::new_v4(), agent());
    v.db.write(move |tx| {
        store::create_profile(tx, strict, "Streng")?;
        store::set_rights(tx, strict, &Rights::default())?;
        store::set_active(tx, strict)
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
async fn an_external_agent_with_two_profiles_has_no_right_until_it_has_one() {
    let v = vault();
    let (one, two, subject) = (Uuid::new_v4(), Uuid::new_v4(), agent());
    let s = subject.clone();
    v.db.write(move |tx| {
        for (profile, name) in [(one, "Eins"), (two, "Zwei")] {
            store::create_profile(tx, profile, name)?;
            store::set_rights(tx, profile, &writing("chat.write"))?;
        }
        // What two devices that chose at once leave behind: two rows, never one write.
        store::add_member(tx, &s, one)?;
        store::add_member(tx, &s, two)
    })
    .await
    .expect("set up");
    let both = {
        let s = subject.clone();
        v.db.read(move |q| rights_of(q, &s)).await.expect("read")
    };
    assert_eq!(both, Rights::default());
    let s = subject.clone();
    v.db.write(move |tx| store::set_agent_profile(tx, &s, two))
        .await
        .expect("pick one");
    let picked =
        v.db.read(move |q| rights_of(q, &subject))
            .await
            .expect("read");
    assert_eq!(normalized(&picked), normalized(&writing("chat.write")));
}

#[tokio::test]
async fn an_external_agent_whose_profile_is_gone_has_standard() {
    let v = vault();
    let (gone, subject) = (Uuid::new_v4(), agent());
    let s = subject.clone();
    v.db.write(move |tx| store::add_member(tx, &s, gone))
        .await
        .expect("write");
    let rights =
        v.db.read(move |q| rights_of(q, &subject))
            .await
            .expect("read");
    assert_eq!(rights, default_rights());
}

#[tokio::test]
async fn an_external_agent_with_a_row_this_build_cannot_read_has_no_right() {
    let v = vault();
    let (profile, subject) = (Uuid::new_v4(), agent());
    let (s, key) = (subject.clone(), subject.key());
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Offen")?;
        store::set_rights(tx, profile, &writing("chat.write"))?;
        store::add_member(tx, &s, profile)?;
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES ('bad-row', ?1, 'future-profile')",
            params![key],
        )
    })
    .await
    .expect("write");
    let rights =
        v.db.read(move |q| rights_of(q, &subject))
            .await
            .expect("read");
    assert_eq!(rights, Rights::default());
}

#[tokio::test]
async fn an_external_agent_is_not_affected_by_an_active_value_this_build_cannot_read() {
    let v = vault();
    let subject = agent();
    v.db.write(|tx| {
        crate::storage::preferences::insert_or_update(
            tx,
            crate::storage::preferences::PrefScope::Vault,
            store::ACTIVE_KEY,
            "from-the-future",
        )
    })
    .await
    .expect("write");
    let rights =
        v.db.read(move |q| rights_of(q, &subject))
            .await
            .expect("read");
    assert_eq!(rights, default_rights());
}
