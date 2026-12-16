//! Tests for the resolver of an external agent (spec 083 FR-006, revised 2026-12-12): it is judged by
//! its one profile alone.

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::resolve::{normalized, rights_of};
use super::store;
use super::test_support::vault;
use super::Subject;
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
async fn an_external_agent_has_the_rights_of_its_profile_and_no_other_profile_matters() {
    let v = vault();
    let (open, strict, subject) = (Uuid::new_v4(), Uuid::new_v4(), agent());
    let s = subject.clone();
    v.db.write(move |tx| {
        store::create_profile(tx, open, "Offen")?;
        store::set_rights(tx, open, &writing("chat.write"))?;
        store::create_profile(tx, strict, "Streng")?;
        store::set_rights(tx, strict, &Rights::default())?;
        store::set_membership(tx, &s, open)
    })
    .await
    .expect("set up");
    let s = subject.clone();
    let rights = v.db.read(move |q| rights_of(q, &s)).await.expect("read");
    assert_eq!(normalized(&rights), normalized(&writing("chat.write")));
}

#[tokio::test]
async fn an_external_agent_in_no_profile_has_standard() {
    let v = vault();
    let (strict, subject) = (Uuid::new_v4(), agent());
    v.db.write(move |tx| {
        store::create_profile(tx, strict, "Streng")?;
        store::set_rights(tx, strict, &Rights::default())?;
        Ok(())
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
async fn an_external_agent_with_two_rows_has_standard_until_it_has_one() {
    let v = vault();
    let (one, two, subject) = (Uuid::new_v4(), Uuid::new_v4(), agent());
    let s = subject.clone();
    v.db.write(move |tx| {
        for (profile, name) in [(one, "Eins"), (two, "Zwei")] {
            store::create_profile(tx, profile, name)?;
            store::set_rights(tx, profile, &writing("chat.write"))?;
        }
        // What an old version leaves behind when two devices chose at once: two rows.
        for profile in [one, two] {
            tx.execute(
                "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
                params![super::scoped_member_id(&s, profile), s.key(), profile.to_string()],
            )?;
        }
        Ok(())
    })
    .await
    .expect("set up");
    let both = {
        let s = subject.clone();
        v.db.read(move |q| rights_of(q, &s)).await.expect("read")
    };
    assert_eq!(both, default_rights(), "two rows read as Standard");
    let s = subject.clone();
    v.db.write(move |tx| store::set_membership(tx, &s, two))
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
    v.db.write(move |tx| {
        // The profile was deleted on another device, which this one has not synced yet.
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
            params![super::member_id(&s), s.key(), gone.to_string()],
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

#[tokio::test]
async fn an_external_agent_with_a_row_this_build_cannot_read_has_no_right() {
    let v = vault();
    let (profile, subject) = (Uuid::new_v4(), agent());
    let key = subject.key();
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Offen")?;
        store::set_rights(tx, profile, &writing("chat.write"))?;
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
