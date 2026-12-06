//! Tests for the skip token of the checks (spec 113 FR-019).

use super::ModelCheckState;

#[test]
fn skip_cancels_the_token_of_the_running_checks() {
    let state = ModelCheckState::default();
    let token = state.begin();
    assert!(!token.is_cancelled());

    state.skip();

    assert!(token.is_cancelled());
}

#[test]
fn skip_without_running_checks_does_nothing_and_is_idempotent() {
    let state = ModelCheckState::default();
    state.skip();
    let token = state.begin();
    state.end();

    state.skip();
    state.skip();

    assert!(!token.is_cancelled(), "a finished run is not touched");
}

#[test]
fn a_new_run_ends_the_one_still_registered() {
    let state = ModelCheckState::default();
    let first = state.begin();

    let second = state.begin();

    assert!(first.is_cancelled());
    assert!(!second.is_cancelled());
}
