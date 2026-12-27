//! When the passphrase of a link is there to open its vault, and when it is gone.

use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::sync::link::join_task::Emit;
use crate::sync::link::status::LinkFailure;

const PASSPHRASE: &str = "a long enough passphrase";

/// A join that keeps a passphrase and is in `state`.
fn join_in(state: LinkJoinState) -> LinkJoin {
    let join = LinkJoin::default();
    join.kept.keep(Arc::new(PASSPHRASE.into()));
    enter(&join, state);
    join
}

fn enter(join: &LinkJoin, state: LinkJoinState) {
    let emit: Emit = Arc::new(|_| {});
    join.set(
        &emit,
        CancellationToken::new(),
        Arc::new(Notify::new()),
        state,
    );
}

fn done() -> LinkJoinState {
    LinkJoinState::Done {
        vault_name: "anna".into(),
    }
}

#[test]
fn a_finished_link_gives_its_passphrase_out_once() {
    let join = join_in(done());

    let (name, passphrase) = join.take_finished().expect("the finished link");

    assert_eq!(name, "anna");
    assert_eq!(passphrase.as_str(), PASSPHRASE);
    assert!(join.take_finished().is_none(), "a second call gets nothing");
}

#[test]
fn a_running_link_gives_nothing_out_and_keeps_it_for_its_end() {
    let join = join_in(LinkJoinState::Searching);

    assert!(join.take_finished().is_none());
    enter(&join, done());

    assert!(join.take_finished().is_some());
}

#[test]
fn a_failed_link_erases_the_passphrase() {
    let join = join_in(LinkJoinState::Failed {
        reason: LinkFailure::Rejected,
    });

    assert!(
        join.kept.take().is_none(),
        "nothing is kept after a failure"
    );
    assert!(join.take_finished().is_none());
}

#[test]
fn an_open_vault_erases_the_passphrase_of_a_finished_link() {
    let join = join_in(done());

    join.forget_passphrase();

    assert!(join.take_finished().is_none());
}
