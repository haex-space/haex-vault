//! Tests for the rights shown while an agent profile is selected.

use uuid::Uuid;

use super::choices;
use super::resolve::rights_of;
use super::store;
use super::test_support::vault;
use super::{Subject, STANDARD_PROFILE_ID};
use crate::mcp_server::grants::{default_rights, Rights};

#[tokio::test]
async fn ambiguous_agent_previews_standard_without_giving_it_those_rights_yet() {
    let v = vault();
    let (one, two, subject) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Subject::Agent(Uuid::new_v4()),
    );
    let stored_subject = subject.clone();
    v.db.write(move |tx| {
        store::create_profile(tx, one, "Eins")?;
        store::create_profile(tx, two, "Zwei")?;
        store::add_member(tx, &stored_subject, one)?;
        store::add_member(tx, &stored_subject, two)
    })
    .await
    .expect("set up conflicting assignments");

    let selected_subject = subject.clone();
    let preview =
        v.db.read(move |q| choices::choices(q, Some(&selected_subject)))
            .await
            .expect("choices");
    assert_eq!(preview.selected, STANDARD_PROFILE_ID);
    assert_eq!(preview.rights, default_rights());

    let actual_subject = subject;
    let actual =
        v.db.read(move |q| rights_of(q, &actual_subject))
            .await
            .expect("actual rights");
    assert_eq!(actual, Rights::default());
}
