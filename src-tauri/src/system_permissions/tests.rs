use std::cell::{Cell, RefCell};

use super::log_word::word;
use super::SystemPermission::{
    AllFiles, Camera, Contacts, LocalNetwork, Microphone, Notifications,
};
use super::*;

/// A phone: which permissions it does not know, which cannot be read, the state of all the others,
/// and what the person answers.
struct Phone {
    missing: Vec<SystemPermission>,
    broken: Vec<SystemPermission>,
    state: Cell<PermissionState>,
    answer: PermissionState,
    asked: RefCell<Vec<SystemPermission>>,
}

impl Phone {
    fn new(state: PermissionState, answer: PermissionState) -> Self {
        Self {
            missing: Vec::new(),
            broken: Vec::new(),
            state: Cell::new(state),
            answer,
            asked: RefCell::default(),
        }
    }
}

impl System for Phone {
    fn known(&self, permission: SystemPermission) -> Answer<bool> {
        Ok(!self.missing.contains(&permission))
    }

    fn check(&self, permission: SystemPermission) -> Answer<PermissionState> {
        assert!(
            !self.missing.contains(&permission),
            "{permission:?} is unknown to the phone and must not be checked"
        );
        if self.broken.contains(&permission) {
            return Err("the plugin gave no answer".to_owned());
        }
        Ok(self.state.get())
    }

    fn request(&self, permission: SystemPermission) -> Answer<PermissionState> {
        self.asked.borrow_mut().push(permission);
        self.state.set(self.answer);
        Ok(self.answer)
    }
}

/// Every answer of the system and the state it is shown as.
const STATES: [(PermissionState, SystemPermissionState); 4] = [
    (PermissionState::Granted, SystemPermissionState::Granted),
    (PermissionState::Prompt, SystemPermissionState::Undecided),
    (
        PermissionState::PromptWithRationale,
        SystemPermissionState::Refused,
    ),
    (PermissionState::Denied, SystemPermissionState::Denied),
];

#[test]
fn every_state_of_the_system_is_listed_as_its_own_and_nothing_is_asked() {
    for (system, expected) in STATES {
        let phone = Phone::new(system, PermissionState::Granted);
        assert_eq!(
            list(&phone),
            SystemPermission::ALL.map(|permission| SystemPermissionEntry {
                permission,
                state: expected
            }),
            "the system says {system:?}"
        );
        assert_eq!(*phone.asked.borrow(), []);
    }
}

#[test]
fn a_permission_the_system_does_not_know_is_not_listed_and_not_asked() {
    let mut phone = Phone::new(PermissionState::Prompt, PermissionState::Granted);
    phone.missing = vec![LocalNetwork, Notifications];

    let listed: Vec<_> = list(&phone).iter().map(|entry| entry.permission).collect();

    assert_eq!(listed, [Camera, AllFiles, Microphone, Contacts]);
    assert_eq!(request(&phone, LocalNetwork), Ok(None));
    assert_eq!(*phone.asked.borrow(), []);
}

#[test]
fn one_that_cannot_be_read_is_unknown_and_hides_no_other() {
    let mut phone = Phone::new(PermissionState::Granted, PermissionState::Granted);
    phone.broken = vec![Camera];

    let listed = list(&phone);

    assert_eq!(listed.len(), SystemPermission::ALL.len(), "{listed:?}");
    for entry in listed {
        let expected = if entry.permission == Camera {
            SystemPermissionState::Unknown
        } else {
            SystemPermissionState::Granted
        };
        assert_eq!(entry.state, expected, "{:?}", entry.permission);
    }
    assert!(
        request(&phone, Camera).is_err(),
        "a request says that it failed"
    );
}

#[test]
fn one_never_answered_or_refused_once_is_asked_and_the_answer_comes_back() {
    for before in [
        PermissionState::Prompt,
        PermissionState::PromptWithRationale,
    ] {
        for (answer, expected) in STATES {
            let phone = Phone::new(before, answer);
            assert_eq!(
                request(&phone, Microphone),
                Ok(Some(expected)),
                "{before:?} answered with {answer:?}"
            );
            assert_eq!(*phone.asked.borrow(), [Microphone]);
        }
    }
}

#[test]
fn one_granted_or_refused_for_good_is_not_asked_again() {
    for decided in [PermissionState::Granted, PermissionState::Denied] {
        let phone = Phone::new(decided, PermissionState::Granted);
        assert_eq!(request(&phone, Contacts), Ok(Some(decided.into())));
        assert_eq!(*phone.asked.borrow(), [], "{decided:?}");
    }
}

#[test]
fn a_change_in_the_settings_shows_at_the_next_reading() {
    let phone = Phone::new(PermissionState::Denied, PermissionState::Denied);
    assert_eq!(
        state(&phone, LocalNetwork),
        Ok(Some(SystemPermissionState::Denied))
    );

    phone.state.set(PermissionState::Granted);

    assert_eq!(
        state(&phone, LocalNetwork),
        Ok(Some(SystemPermissionState::Granted))
    );
}

#[test]
fn the_log_calls_everything_that_blocks_local_traffic_denied() {
    for (state, expected) in [
        (None, "not required"),
        (Some(SystemPermissionState::Granted), "granted"),
        (Some(SystemPermissionState::Undecided), "denied"),
        (Some(SystemPermissionState::Refused), "denied"),
        (Some(SystemPermissionState::Denied), "denied"),
        (Some(SystemPermissionState::Unknown), "unknown"),
    ] {
        assert_eq!(word(state), expected, "{state:?}");
    }
}

#[test]
fn the_window_reads_the_names_of_the_contract() {
    let entry = SystemPermissionEntry {
        permission: AllFiles,
        state: SystemPermissionState::Undecided,
    };
    assert_eq!(
        serde_json::to_value(entry).unwrap(),
        serde_json::json!({ "permission": "allFiles", "state": "undecided" })
    );
}
