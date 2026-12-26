use std::cell::Cell;

use super::*;

/// A phone that knows the permission or not, its state, and what the person answers.
struct Phone {
    required: bool,
    state: Cell<PermissionState>,
    answer: PermissionState,
    asked: Cell<u32>,
}

impl Phone {
    fn new(required: bool, state: PermissionState, answer: PermissionState) -> Self {
        Self {
            required,
            state: Cell::new(state),
            answer,
            asked: Cell::new(0),
        }
    }
}

impl System for Phone {
    fn required(&self) -> std::result::Result<bool, String> {
        Ok(self.required)
    }

    fn check(&self) -> std::result::Result<PermissionState, String> {
        assert!(self.required, "an unknown permission must not be checked");
        Ok(self.state.get())
    }

    fn request(&self) -> std::result::Result<PermissionState, String> {
        self.asked.set(self.asked.get() + 1);
        self.state.set(self.answer);
        Ok(self.answer)
    }
}

#[test]
fn a_system_without_the_permission_needs_none_and_asks_nothing() {
    let phone = Phone::new(false, PermissionState::Prompt, PermissionState::Granted);

    assert_eq!(state(&phone), Ok(LocalNetwork::NotRequired));
    assert_eq!(request(&phone), Ok(LocalNetwork::NotRequired));
    assert_eq!(phone.asked.get(), 0);
}

#[test]
fn reading_the_state_never_asks() {
    for (system, expected) in [
        (PermissionState::Granted, LocalNetwork::Granted),
        (PermissionState::Prompt, LocalNetwork::Undecided),
        (
            PermissionState::PromptWithRationale,
            LocalNetwork::Undecided,
        ),
        (PermissionState::Denied, LocalNetwork::Denied),
    ] {
        let phone = Phone::new(true, system, PermissionState::Granted);
        assert_eq!(state(&phone), Ok(expected));
        assert_eq!(phone.asked.get(), 0);
    }
}

#[test]
fn an_undecided_permission_is_asked_and_the_answer_comes_back() {
    for (answer, expected) in [
        (PermissionState::Granted, LocalNetwork::Granted),
        (PermissionState::Denied, LocalNetwork::Denied),
    ] {
        let phone = Phone::new(true, PermissionState::Prompt, answer);
        assert_eq!(request(&phone), Ok(expected));
        assert_eq!(phone.asked.get(), 1);
    }
}

#[test]
fn a_decided_permission_is_not_asked_again() {
    for decided in [PermissionState::Granted, PermissionState::Denied] {
        let phone = Phone::new(true, decided, PermissionState::Granted);
        assert_eq!(request(&phone), Ok(read(decided)));
        assert_eq!(phone.asked.get(), 0);
    }
}

#[test]
fn a_change_in_the_settings_shows_at_the_next_reading() {
    let phone = Phone::new(true, PermissionState::Denied, PermissionState::Denied);
    assert_eq!(state(&phone), Ok(LocalNetwork::Denied));

    phone.state.set(PermissionState::Granted);

    assert_eq!(state(&phone), Ok(LocalNetwork::Granted));
}
