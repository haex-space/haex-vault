//! A first run held back for a mass delete keeps the person's merge decisions until the confirmed
//! run (spec 051 FR-016).

use super::*;
use crate::contacts::phone::test_rig::Rig;
use crate::contacts::phone::test_support::{name, phone, GOOGLE, LOCAL};
use crate::contacts::phone::{MassDecision, PairDecision, Paused};
use crate::contacts::service::test_support::{person, value};
use crate::contacts::service::Caller;

/// A synced phone, switched off and on again, with many deletions and an uncertain pair the
/// person merged: the first run is held back.
async fn held_first_run() -> Rig {
    let rig = Rig::new();
    let raws: Vec<i64> = (0..100)
        .map(|n| {
            rig.book.add(
                LOCAL,
                vec![
                    name("Person", &format!("{n:03}")),
                    phone(&format!("0170 {n:07}"), 2),
                ],
            )
        })
        .collect();
    rig.start();
    rig.disable();
    rig.vault
        .service
        .create(
            &Caller::User,
            &[],
            person("Anna", "Beck", vec![value("phone", "home", "030 5550101")]),
        )
        .await
        .expect("create");
    rig.book
        .add(GOOGLE, vec![name("Anna", "Beck"), phone("0171 1234567", 2)]);
    for raw in &raws[..11] {
        rig.book.delete(*raw);
    }
    rig.enable();
    let review = rig.review();
    assert_eq!(review.uncertain.len(), 1);
    let decided = [PairDecision {
        pair_id: review.uncertain[0].id.clone(),
        merge: true,
    }];
    let summary = rig.run(Mode::First(&decided)).expect("first run");
    assert_eq!(summary.paused, Some(Paused::MassDelete));
    assert_eq!(
        rig.status().mass_delete.map(|held| held.from_phone),
        Some(11)
    );
    rig
}

#[tokio::test]
async fn the_confirmed_delete_merges_as_decided() {
    let rig = held_first_run().await;
    rig.run(Mode::Decided(MassDecision::Delete))
        .expect("delete");
    assert_eq!(rig.headers().len(), 90, "89 left and one merged Anna");
}

#[tokio::test]
async fn keeping_the_deleted_contacts_merges_as_decided() {
    let rig = held_first_run().await;
    rig.run(Mode::Decided(MassDecision::Keep)).expect("keep");
    assert_eq!(rig.headers().len(), 101, "100 kept and one merged Anna");
}
