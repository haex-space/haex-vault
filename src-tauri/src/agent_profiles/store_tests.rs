//! Tests for the three tables of agent profiles (spec 083 T009): profiles, memberships, the active
//! profile, deletes.

use uuid::Uuid;

use super::store;
use super::test_support::vault;
use super::{member_id, scoped_member_id, Subject, STANDARD_PROFILE_ID};
use crate::mcp_server::grants::{OperateLevel, Rights};
use crate::storage::query::Query;

fn agent() -> Subject {
    Subject::Agent(Uuid::new_v4())
}

/// A model still has one member row per membership (until the resolver stops reading them, T116).
fn model() -> Subject {
    Subject::Model(Uuid::new_v4().to_string())
}

fn reading(scope: &str) -> Rights {
    Rights {
        operate: [(scope.to_owned(), OperateLevel::Read)]
            .into_iter()
            .collect(),
        ..Rights::default()
    }
}

#[test]
fn a_subject_is_written_and_read_back_as_stored() {
    let id = Uuid::new_v4();
    for subject in [Subject::Agent(id), Subject::Model("p1:gpt".to_owned())] {
        assert_eq!(Subject::parse(&subject.key()), Some(subject));
    }
    assert_eq!(Subject::parse("agent:not-a-uuid"), None);
    assert_eq!(Subject::parse("model:"), None);
    assert_eq!(Subject::parse("device:x"), None);
}

#[test]
fn the_member_id_is_a_function_of_the_subject_alone() {
    let (subject, one, two) = (agent(), Uuid::new_v4(), Uuid::new_v4());
    assert_eq!(member_id(&subject), member_id(&subject.clone()));
    assert_ne!(member_id(&subject), member_id(&agent()));
    assert_ne!(
        scoped_member_id(&subject, one),
        scoped_member_id(&subject, two)
    );
    assert_ne!(member_id(&subject), scoped_member_id(&subject, one));
}

#[tokio::test]
async fn a_model_is_a_member_of_several_profiles_and_adding_twice_leaves_one_row_each() {
    let v = vault();
    let (one, two, subject) = (Uuid::new_v4(), Uuid::new_v4(), model());
    let s = subject.clone();
    v.db.write(move |tx| {
        store::create_profile(tx, one, "Eins")?;
        store::create_profile(tx, two, "Zwei")?;
        store::add_member(tx, &s, one)?;
        store::add_member(tx, &s, two)?;
        store::add_member(tx, &s, two)?;
        Ok(())
    })
    .await
    .expect("add");
    let key = subject.key();
    let (in_one, in_two, own) =
        v.db.read(move |q| {
            Ok((
                store::members(q, one)?,
                store::members(q, two)?,
                store::memberships(q, &subject)?,
            ))
        })
        .await
        .expect("read");
    assert_eq!(
        in_one,
        vec![key.clone()],
        "adding to the second keeps the first"
    );
    assert_eq!(in_two, vec![key]);
    let mut profiles = own.profiles;
    profiles.sort();
    let mut expected = vec![one, two];
    expected.sort();
    assert_eq!(profiles, expected);
    assert!(!own.unreadable);
}

#[tokio::test]
async fn an_agent_or_provider_added_to_a_second_profile_leaves_the_first_and_has_one_row() {
    for subject in [agent(), Subject::Provider(Uuid::new_v4())] {
        let v = vault();
        let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
        let s = subject.clone();
        v.db.write(move |tx| {
            store::create_profile(tx, one, "Eins")?;
            store::create_profile(tx, two, "Zwei")?;
            store::add_member(tx, &s, one)?;
            store::add_member(tx, &s, two)?;
            store::add_member(tx, &s, two)
        })
        .await
        .expect("add");
        let key = subject.key();
        let (in_one, in_two, own) = {
            let s = subject.clone();
            v.db.read(move |q| {
                Ok((
                    store::members(q, one)?,
                    store::members(q, two)?,
                    store::memberships(q, &s)?,
                ))
            })
            .await
            .expect("read")
        };
        assert!(in_one.is_empty(), "{key}: the first profile is left");
        assert_eq!(in_two, vec![key.clone()]);
        assert_eq!(own.profiles, vec![two]);
        assert_eq!(
            member_ids(&v).await.expect("rows"),
            vec![member_id(&subject)]
        );
    }
}

#[tokio::test]
async fn choosing_standard_for_a_subject_with_nothing_writes_no_row_and_replaces_a_row_with_one() {
    let v = vault();
    let (one, subject) = (Uuid::new_v4(), agent());
    let s = subject.clone();
    v.db.write(move |tx| store::set_membership(tx, &s, STANDARD_PROFILE_ID))
        .await
        .expect("nothing to replace");
    assert!(member_ids(&v).await.expect("rows").is_empty());

    let s = subject.clone();
    v.db.write(move |tx| {
        store::create_profile(tx, one, "Eins")?;
        store::set_membership(tx, &s, one)?;
        store::set_membership(tx, &s, STANDARD_PROFILE_ID)
    })
    .await
    .expect("back to Standard");
    let own = memberships_of(&v, &subject).await.expect("read");
    assert!(own.profiles.is_empty() && !own.unreadable);
    assert_eq!(
        member_ids(&v).await.expect("rows"),
        vec![member_id(&subject)],
        "an update of the one row, not a delete"
    );
}

#[tokio::test]
async fn removing_one_membership_of_a_model_keeps_the_others_and_standard_has_no_row() {
    let v = vault();
    let (one, two, subject) = (Uuid::new_v4(), Uuid::new_v4(), model());
    let s = subject.clone();
    v.db.write(move |tx| {
        store::create_profile(tx, one, "Eins")?;
        store::create_profile(tx, two, "Zwei")?;
        store::add_member(tx, &s, one)?;
        store::add_member(tx, &s, two)?;
        store::add_member(tx, &s, STANDARD_PROFILE_ID)?;
        store::remove_member(tx, &s, one)
    })
    .await
    .expect("change");
    let own =
        v.db.read(move |q| store::memberships(q, &subject))
            .await
            .expect("read");
    assert_eq!(own.profiles, vec![two], "Standard is implicit, never a row");
}

#[tokio::test]
async fn a_legacy_membership_row_can_be_removed_by_its_subject_and_profile() {
    let v = vault();
    let (profile, subject) = (Uuid::new_v4(), agent());
    let key = subject.key();
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Alt")?;
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES ('legacy-id', ?1, ?2)",
            haex_crdt::rusqlite::params![key, profile.to_string()],
        )?;
        store::remove_member(tx, &subject, profile)
    })
    .await
    .expect("remove stale row");
    let members =
        v.db.read(move |q| store::members(q, profile))
            .await
            .expect("read");
    assert!(members.is_empty());
}

#[tokio::test]
async fn the_active_profile_is_one_vault_value_and_standard_unsets_it() {
    let v = vault();
    let profile = Uuid::new_v4();
    assert_eq!(
        v.db.read(|q| store::active(q)).await.expect("read"),
        store::Active::Unset
    );
    v.db.write(move |tx| store::set_active(tx, profile))
        .await
        .expect("set");
    assert_eq!(
        v.db.read(|q| store::active(q)).await.expect("read"),
        store::Active::Profile(profile)
    );
    v.db.write(|tx| store::set_active(tx, STANDARD_PROFILE_ID))
        .await
        .expect("set");
    assert_eq!(
        v.db.read(|q| store::active(q)).await.expect("read"),
        store::Active::Unset
    );
}

async fn memberships_of(
    v: &super::test_support::Vault,
    subject: &Subject,
) -> crate::error::Result<store::Memberships> {
    let subject = subject.clone();
    v.db.read(move |q| store::memberships(q, &subject)).await
}

async fn member_ids(v: &super::test_support::Vault) -> crate::error::Result<Vec<String>> {
    v.db.read(|q| {
        q.query_map(
            "SELECT id FROM haex_agent_profile_members ORDER BY id",
            haex_crdt::rusqlite::params![],
            |row| row.get::<_, String>(0),
        )
    })
    .await
}

#[tokio::test]
async fn a_row_with_another_id_is_read_and_replaced_by_the_next_write_never_rewritten() {
    use haex_crdt::rusqlite::params;
    let v = vault();
    let (profile, other, subject) = (Uuid::new_v4(), Uuid::new_v4(), agent());
    let old = scoped_member_id(&subject, profile);
    let (s, old_id) = (subject.clone(), old.clone());
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Alt")?;
        store::create_profile(tx, other, "Neu")?;
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
            params![old_id, s.key(), profile.to_string()],
        )?;
        Ok(())
    })
    .await
    .expect("a row from before");
    let before = memberships_of(&v, &subject).await.expect("read");
    assert_eq!(
        before.profiles,
        vec![profile],
        "the old row is a membership"
    );
    assert!(!before.unreadable);

    // Choosing what the subject has writes nothing; choosing another profile replaces the row.
    let s = subject.clone();
    v.db.write(move |tx| store::set_membership(tx, &s, profile))
        .await
        .expect("choose again");
    assert_eq!(member_ids(&v).await.expect("rows"), vec![old.clone()]);
    let s = subject.clone();
    v.db.write(move |tx| store::set_membership(tx, &s, other))
        .await
        .expect("choose another");
    assert_eq!(
        member_ids(&v).await.expect("rows"),
        vec![member_id(&subject)]
    );
    assert_eq!(
        memberships_of(&v, &subject).await.expect("read").profiles,
        vec![other]
    );
}

#[tokio::test]
async fn two_rows_of_one_agent_or_provider_read_as_standard_until_a_write_leaves_one() {
    use haex_crdt::rusqlite::params;
    for subject in [agent(), Subject::Provider(Uuid::new_v4())] {
        let v = vault();
        let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
        let s = subject.clone();
        v.db.write(move |tx| {
            store::create_profile(tx, one, "Eins")?;
            store::create_profile(tx, two, "Zwei")?;
            for profile in [one, two] {
                tx.execute(
                    "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
                    params![scoped_member_id(&s, profile), s.key(), profile.to_string()],
                )?;
            }
            Ok(())
        })
        .await
        .expect("two rows");
        let read = memberships_of(&v, &subject).await.expect("read");
        assert!(
            read.profiles.is_empty() && !read.unreadable,
            "{}",
            subject.key()
        );

        let s = subject.clone();
        v.db.write(move |tx| store::set_membership(tx, &s, one))
            .await
            .expect("choose");
        assert_eq!(
            member_ids(&v).await.expect("rows"),
            vec![member_id(&subject)]
        );
        assert_eq!(
            memberships_of(&v, &subject).await.expect("read").profiles,
            vec![one]
        );
    }
}

#[tokio::test]
async fn assigning_a_deleted_profile_keeps_the_existing_assignment() {
    let v = vault();
    let (kept, deleted, subject) = (Uuid::new_v4(), Uuid::new_v4(), agent());
    let stored_subject = subject.clone();
    v.db.write(move |tx| {
        store::create_profile(tx, kept, "Vorhanden")?;
        store::create_profile(tx, deleted, "Gelöscht")?;
        store::set_membership(tx, &stored_subject, kept)
    })
    .await
    .expect("set up");
    v.db.write(move |tx| {
        store::delete_profile(tx, deleted)
            .map(|_| ())
            .map_err(Into::into)
    })
    .await
    .expect("delete selected profile");

    let selected_subject = subject.clone();
    let result =
        v.db.write(move |tx| store::set_membership(tx, &selected_subject, deleted))
            .await;
    assert!(result.is_err(), "a deleted profile cannot be selected");
    assert_eq!(
        memberships_of(&v, &subject).await.expect("read").profiles,
        vec![kept]
    );
}

#[tokio::test]
async fn the_first_edit_of_standard_writes_its_row_and_it_stays_fixed() {
    let v = vault();
    let before =
        v.db.read(|q| store::profile(q, STANDARD_PROFILE_ID))
            .await
            .expect("read");
    assert!(before.is_none(), "Standard has no row until it is edited");
    v.db.write(|tx| store::set_rights(tx, STANDARD_PROFILE_ID, &reading("wm.read")))
        .await
        .expect("edit");
    let after =
        v.db.read(|q| store::profile(q, STANDARD_PROFILE_ID))
            .await
            .expect("read");
    assert_eq!(after.map(|p| p.id), Some(STANDARD_PROFILE_ID));
    let renamed = v
        .db
        .write(|tx| store::rename_profile(tx, STANDARD_PROFILE_ID, "Anders").map_err(Into::into))
        .await;
    assert!(renamed.is_err(), "Standard keeps its name");
    let deleted =
        v.db.write(|tx| store::delete_profile(tx, STANDARD_PROFILE_ID).map_err(Into::into))
            .await;
    assert!(deleted.is_err(), "Standard cannot be deleted");
}

#[tokio::test]
async fn profiles_may_share_a_name_and_an_empty_name_is_refused() {
    let v = vault();
    let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
    v.db.write(move |tx| {
        store::create_profile(tx, one, "Vorsichtig")?;
        store::create_profile(tx, two, "Vorsichtig")?;
        Ok(())
    })
    .await
    .expect("two profiles, one name");
    let names =
        v.db.read(|q| {
            Ok(store::profiles(q)?
                .into_iter()
                .map(|p| p.name)
                .collect::<Vec<_>>())
        })
        .await
        .expect("read");
    assert_eq!(names, vec!["Vorsichtig", "Vorsichtig"]);
    let empty =
        v.db.write(|tx| store::create_profile(tx, Uuid::new_v4(), "  ").map_err(Into::into))
            .await;
    assert!(empty.is_err());
}

#[tokio::test]
async fn deleting_a_profile_removes_its_memberships_and_leaves_markers() {
    let v = vault();
    let (profile, a, b) = (Uuid::new_v4(), agent(), Subject::Model("m".to_owned()));
    let (sa, sb) = (a.clone(), b.clone());
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Weg")?;
        store::set_rights(tx, profile, &reading("chat.read"))?;
        store::add_member(tx, &sa, profile)?;
        store::add_member(tx, &sb, profile)?;
        Ok(())
    })
    .await
    .expect("set up");
    let moved =
        v.db.write(move |tx| store::delete_profile(tx, profile).map_err(Into::into))
            .await
            .expect("delete");
    assert_eq!(moved, 2, "the page names this number before it deletes");
    let (row, grants, member, markers) = v
        .db
        .read(move |q| {
            let markers: Vec<String> = q.query_map(
                "SELECT table_name FROM haex_deleted_rows WHERE table_name LIKE 'haex_agent_profile%'",
                &[],
                |r| r.get(0),
            )?;
            Ok((
                store::profile(q, profile)?,
                store::rights_rows(q, profile)?,
                store::members(q, profile)?,
                markers,
            ))
        })
        .await
        .expect("read");
    assert!(row.is_none() && grants.is_empty() && member.is_empty());
    for table in [
        "haex_agent_profiles",
        "haex_agent_profile_grants",
        "haex_agent_profile_members",
    ] {
        assert!(markers.iter().any(|m| m == table), "{table} left a marker");
    }
}

#[tokio::test]
async fn revoking_an_agent_removes_its_memberships_and_keeps_the_profile() {
    let v = super::test_support::vault();
    let (device, agent, other) = (
        v.device,
        super::test_support::registered(&v, "claude-code").await,
        super::test_support::registered(&v, "codex").await,
    );
    let profile = Uuid::new_v4();
    v.db.write(move |tx| {
        store::create_profile(tx, profile, "Geteilt")?;
        store::add_member(tx, &Subject::Agent(agent), profile)?;
        store::add_member(tx, &Subject::Agent(other), profile)
    })
    .await
    .expect("two agents share a profile");
    let removed =
        v.db.write(move |tx| crate::mcp_server::manage::revoke(tx, device, agent))
            .await
            .expect("revoke");
    assert!(removed);
    let (members, row) =
        v.db.read(move |q| Ok((store::members(q, profile)?, store::profile(q, profile)?)))
            .await
            .expect("read");
    assert_eq!(
        members,
        vec![Subject::Agent(other).key()],
        "only the other agent is left"
    );
    assert!(row.is_some(), "a profile outlives an agent");
}
