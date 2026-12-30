//! The link question in the consent register (spec 126 T020).

use std::sync::Mutex;

use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::consent::{Decided, OpenQuestion};

/// A host with a device waiting under code 1; `remote` keeps the tests' questions apart.
fn waiting(remote: &str) -> (Arc<Shared>, oneshot::Receiver<Decision>) {
    let shared = Arc::new(Shared {
        slot: Mutex::new(Slot::CodeShown {
            id: 1,
            cancel: CancellationToken::new(),
        }),
        next_id: Mutex::new(1),
        emit: Arc::new(|_| {}),
    });
    let (decide, answer) = oneshot::channel();
    shared.awaiting(1, "laptop".into(), remote.into(), decide);
    enter(&shared, 1, "laptop", remote);
    (shared, answer)
}

fn question(remote: &str) -> Option<OpenQuestion> {
    let id = format!("link:{remote}");
    consent::register()
        .questions()
        .into_iter()
        .find(|open| open.id == id)
}

#[test]
fn a_plain_yes_is_not_enough_and_a_no_declines_the_device() {
    let (_shared, mut answer) = waiting("aa");

    assert_eq!(
        consent::register().decide("link:aa", true),
        Decided::Needs(Missing::Choice)
    );
    assert_eq!(consent::register().decide("link:aa", false), Decided::Taken);

    assert!(matches!(answer.try_recv(), Ok(Decision::Reject)));
    assert!(question("aa").is_none());
}

#[test]
fn the_question_goes_with_the_code() {
    let (shared, _answer) = waiting("bb");
    assert!(question("bb").is_some());

    shared.finish(1);

    assert!(question("bb").is_none());
}
