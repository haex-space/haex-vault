//! The gate for clicks of an agent (spec 126 T027, `contracts/input-gate.md`).

use std::time::{Duration, Instant};

use super::super::gate_lists::{ALWAYS, BY_RIGHT};
use super::{Area, DesktopGate, Operator, ARRIVAL};
use crate::mcp_server::grants::{
    default_rights, OperateLevel, PasswordLevel, PasswordRights, Rights,
};

/// A command that is on no list, like one that is added later.
const UNLISTED: &str = "brand_new_command";
const TICK: Duration = Duration::from_millis(1);

fn chat(level: OperateLevel) -> Rights {
    Rights {
        operate: ["chat.read", "chat.write"]
            .map(|scope| (scope.to_owned(), level))
            .into(),
        ..Rights::default()
    }
}

fn here(rights: Rights) -> Operator {
    Operator::Here {
        agent: "Hex".to_owned(),
        rights: Box::new(rights),
    }
}

fn closed(operator: Operator) -> DesktopGate {
    let gate = DesktopGate::default();
    gate.close(operator);
    gate
}

#[test]
fn it_is_open_until_an_agent_operates() {
    let gate = DesktopGate::default();
    assert!(gate.is_open());
    assert!(gate.admits(UNLISTED));
}

#[test]
fn while_an_agent_operates_only_listed_commands_run() {
    let gate = closed(here(chat(OperateLevel::Read)));
    assert!(!gate.is_open());
    for refused in [
        UNLISTED,
        "respond_tool_permission",
        "mcp_registration_answer",
        "agent_profile_rights_set",
        "open_instance",
        "passwords_reveal",
        "set_pref",
    ] {
        assert!(!gate.admits(refused), "{refused} runs");
    }
    for always in ALWAYS {
        assert!(gate.admits(always), "{always} is refused");
    }
}

#[test]
fn a_right_opens_its_area_as_far_as_it_goes() {
    let reads = closed(here(chat(OperateLevel::Read)));
    assert!(reads.admits("list_threads"));
    assert!(!reads.admits("delete_thread"), "reading is not deleting");
    let writes = closed(here(chat(OperateLevel::Write)));
    assert!(writes.admits("delete_thread"));
    let without = closed(here(Rights::default()));
    assert!(!without.admits("list_threads"));
}

/// Seeing and copying a password is reading (operator, 2026-12-27).
#[test]
fn the_right_to_read_passwords_shows_and_copies_them() {
    let read = Rights {
        passwords: Some(PasswordRights {
            level: PasswordLevel::Read,
            tags: None,
            default_tag: None,
        }),
        ..Rights::default()
    };
    let gate = closed(here(read));
    for command in [
        "passwords_load_overview",
        "passwords_reveal",
        "passwords_copy_field",
        "passwords_totp_code",
    ] {
        assert!(gate.admits(command), "{command} is refused");
    }
    assert!(!gate.admits("passwords_update_item"), "reading changes");
    let without = closed(here(chat(OperateLevel::Write)));
    assert!(!without.admits("passwords_reveal"));
}

#[test]
fn new_rights_count_from_the_next_command_on() {
    let gate = closed(here(chat(OperateLevel::Write)));
    assert!(gate.admits("list_threads"));
    gate.close(here(Rights::default()));
    assert!(!gate.admits("list_threads"));
}

/// The rights of this vault's profiles say nothing about an agent of another vault.
#[test]
fn an_agent_of_another_vault_opens_no_area() {
    let gate = closed(Operator::Elsewhere);
    for (command, _) in BY_RIGHT {
        assert!(!gate.admits(command), "{command} runs");
    }
    assert!(gate.admits("close_instance"));
}

#[test]
fn it_opens_after_the_last_input_arrived_and_the_window_answered() {
    let gate = closed(here(default_rights()));
    let start = Instant::now();
    assert_eq!(
        gate.begin_round_trip(start + ARRIVAL * 9),
        None,
        "still running"
    );
    gate.quiet(start);
    assert_eq!(gate.begin_round_trip(start + ARRIVAL - TICK), None);
    let trip = gate.begin_round_trip(start + ARRIVAL).expect("asks");
    assert!(!gate.admits(UNLISTED), "no answer yet");
    assert!(gate.finish_round_trip(trip));
    assert!(gate.is_open());
    assert!(gate.admits(UNLISTED));
}

#[test]
fn an_answer_to_an_old_question_opens_nothing() {
    let gate = closed(here(default_rights()));
    let start = Instant::now();
    gate.quiet(start);
    let old = gate.begin_round_trip(start + ARRIVAL).expect("asks");
    gate.close(here(default_rights()));
    assert!(!gate.finish_round_trip(old), "the agent went on");
    gate.quiet(start + ARRIVAL);
    assert!(!gate.finish_round_trip(old), "it paused again");
    let first = gate.begin_round_trip(start + ARRIVAL * 2).expect("asks");
    let second = gate.begin_round_trip(start + ARRIVAL * 2).expect("asks");
    assert!(!gate.finish_round_trip(old), "it asked again");
    assert!(!gate.finish_round_trip(first), "only the last one counts");
    assert!(gate.finish_round_trip(second));
}

#[test]
fn an_open_gate_has_nothing_to_ask() {
    let gate = DesktopGate::default();
    gate.quiet(Instant::now());
    assert!(gate.is_open(), "a pause closes nothing");
    assert_eq!(gate.begin_round_trip(Instant::now() + ARRIVAL * 2), None);
}

#[test]
fn every_listed_area_can_be_given() {
    let everything = Rights {
        operate: crate::mcp_server::grants::PROFILE_OPERATE_SCOPES
            .map(|scope| (scope.to_owned(), OperateLevel::Write))
            .into(),
        passwords: Some(PasswordRights {
            level: PasswordLevel::ReadWrite,
            tags: None,
            default_tag: None,
        }),
        ..default_rights()
    };
    for (command, Area(scope, effect)) in BY_RIGHT {
        assert!(
            crate::mcp_server::grants::covers_whole_area(&everything, scope, *effect),
            "no right gives {command}"
        );
    }
}
