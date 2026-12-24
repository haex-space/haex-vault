//! Error tones, spoken questions, the delegate notice, closing the vault and ending a running round.

use super::*;

#[test]
fn a_round_that_cannot_start_plays_the_error_tone_and_listens_again() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Hallo");
    assert_eq!(
        rig.on(Input::TurnFailed { round: 1 }),
        [Call::Tone(ToneId::Error)]
    );
    assert_eq!(rig.phase(), Phase::FollowUp);
    assert_eq!(rig.wake_up(), [Call::Listen(2)]);
}

#[test]
fn an_open_question_is_spoken_and_answered_in_the_window() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Schick die Mail");
    let question = OpenQuestion {
        id: "q1".to_owned(),
        kind: QuestionKind::Approval,
        text: "mail.send".to_owned(),
    };
    let calls = rig.turn(1, Output::Event(Event::Question(question)));
    assert_eq!(
        calls,
        [
            Call::Tone(ToneId::Question),
            Call::Say("mail.send".to_owned()),
        ]
    );
    let shown = rig.ports.published.last().expect("published");
    assert_eq!(shown.phase, Phase::AwaitingAnswer);
    assert_eq!(
        shown.open_question.as_ref().map(|q| q.text.as_str()),
        Some("mail.send")
    );
    rig.on(Input::Played(1));
    assert_eq!(rig.wake_up(), [Call::Listen(2)]);

    // Approved in the window: the turn goes on.
    let calls = rig.on(Input::ApprovalDecided {
        id: "q1".to_owned(),
        allow: true,
    });
    assert_eq!(
        calls,
        [Call::StopListening, Call::Listen(3)],
        "haex listens on while the round runs (operator 2026-11-06)"
    );
    assert_eq!(rig.phase(), Phase::Thinking);
}

/// haex asked for approvals `ids` and listens for the answer to the first one.
fn asking(ids: &[&str]) -> Rig {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Schick die Mail");
    for id in ids {
        ask(&mut rig, id, QuestionKind::Approval);
    }
    listening(&mut rig);
    rig
}

fn ask(rig: &mut Rig, id: &str, kind: QuestionKind) {
    rig.turn(
        1,
        Output::Event(Event::Question(OpenQuestion {
            id: id.to_owned(),
            kind,
            text: format!("Soll ich {id}?"),
        })),
    );
}

/// Everything said has sounded; returns the listener that starts then.
fn listening(rig: &mut Rig) -> u64 {
    let said = rig.ports.tickets;
    let mut calls = rig.on(Input::Played(said));
    calls.extend(rig.wake_up());
    calls
        .iter()
        .find_map(|call| match call {
            Call::Listen(id) => Some(*id),
            _ => None,
        })
        .expect("a listener")
}

#[test]
fn a_spoken_yes_approves_and_the_round_goes_on() {
    let mut rig = asking(&["q1"]);
    let calls = rig.heard(2, "Ja, mach das");
    assert!(calls.contains(&Call::Decide("q1".to_owned(), true)));
    assert_eq!(rig.phase(), Phase::Thinking);
    assert!(
        !calls.iter().any(|c| matches!(c, Call::StartTurn { .. })),
        "the answer never reaches the model"
    );
}

#[test]
fn two_approvals_are_answered_one_after_the_other() {
    let mut rig = asking(&["q1", "q2"]);
    let calls = rig.heard(2, "Ja");
    assert!(calls.contains(&Call::Decide("q1".to_owned(), true)));
    assert!(calls.contains(&Call::Say("Soll ich q2?".to_owned())));
    let listener = listening(&mut rig);
    let calls = rig.heard(listener, "Nein, lass das");
    assert!(calls.contains(&Call::Decide("q2".to_owned(), false)));
    assert_eq!(rig.phase(), Phase::Thinking);
}

#[test]
fn an_unclear_answer_is_asked_once_more_and_then_counts_as_no() {
    let mut rig = asking(&["q1"]);
    let calls = rig.heard(2, "Ja, aber nicht an Jonas");
    assert!(calls.contains(&Call::Say(phrases::yes_or_no("de"))));
    assert!(!calls.iter().any(|c| matches!(c, Call::Decide(..))));
    let listener = listening(&mut rig);
    let calls = rig.heard(listener, "Was meinst du");
    assert!(calls.contains(&Call::Say(phrases::no_clear_yes("de"))));
    assert!(calls.contains(&Call::Decide("q1".to_owned(), false)));
}

#[test]
fn silence_leaves_the_question_open() {
    let mut rig = asking(&["q1"]);
    let mut listener = 2;
    for _ in 0..3 {
        let calls = rig.heard(listener, "");
        assert!(!calls.iter().any(|c| matches!(c, Call::Decide(..))));
        assert_eq!(rig.phase(), Phase::AwaitingAnswer);
        listener = listening(&mut rig);
    }
    assert!(rig
        .heard(listener, "Ja")
        .contains(&Call::Decide("q1".to_owned(), true)));
}

#[test]
fn a_yes_meant_for_a_question_the_window_answered_does_not_approve_the_next() {
    let mut rig = asking(&["q1", "q2"]);
    rig.on(Input::ApprovalDecided {
        id: "q1".to_owned(),
        allow: false,
    });
    assert!(rig.heard(2, "Ja").is_empty(), "that listener is stopped");
    let listener = listening(&mut rig);
    assert!(rig
        .heard(listener, "Ja")
        .contains(&Call::Decide("q2".to_owned(), true)));
}

#[test]
fn an_answer_in_the_window_silences_only_the_question() {
    let stopped = |calls: &[Call]| -> Vec<u64> {
        let ticket = |call: &Call| match call {
            Call::StopTicket(ticket) => Some(*ticket),
            _ => None,
        };
        calls.iter().filter_map(ticket).collect()
    };
    let decided = |id: &str| Input::ApprovalDecided {
        id: id.to_owned(),
        allow: true,
    };
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Schick die Mail");
    rig.turn(1, say("Ich schaue nach."));
    let before = rig.ports.tickets;
    ask(&mut rig, "q1", QuestionKind::Approval);
    let question = rig.ports.tickets;
    assert!(question > before);
    let calls = rig.on(decided("other"));
    assert_eq!(stopped(&calls), [0; 0]);
    let calls = rig.on(decided("q1"));
    assert_eq!(stopped(&calls), [question]);
    assert!(!calls.contains(&Call::StopOutput));

    // Nothing to silence once the question has sounded.
    let mut rig = asking(&["q1"]);
    let calls = rig.on(decided("q1"));
    assert_eq!(stopped(&calls), [0; 0]);
}

#[test]
fn a_question_for_the_window_takes_no_spoken_yes_but_a_no() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Merk dir das");
    ask(&mut rig, "q1", QuestionKind::Screen);
    for _ in 0..3 {
        let listener = listening(&mut rig);
        let calls = rig.heard(listener, "Ja");
        assert!(!calls.iter().any(|c| matches!(c, Call::Decide(..))));
        assert!(calls.contains(&Call::Say("Soll ich q1?".to_owned())));
        assert_eq!(rig.phase(), Phase::AwaitingAnswer);
    }
    let listener = listening(&mut rig);
    assert!(rig
        .heard(listener, "Nein")
        .contains(&Call::Decide("q1".to_owned(), false)));
}

#[test]
fn the_delegate_notice_is_due_until_said() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Hallo");
    rig.turn(1, Output::SpokeDelegateNotice);
    rig.turn(1, ENDED);
    rig.wake_up();
    let calls = rig.heard(2, "Noch eine Frage");
    assert!(calls.iter().any(|c| matches!(
        c,
        Call::StartTurn {
            delegate_notice_due: false,
            ..
        }
    )));
}

#[test]
fn closing_the_vault_releases_everything() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Was gibt es Neues?");
    rig.turn(1, FIRST);
    rig.turn(1, say("Nichts."));
    let calls = rig.on(Input::VaultClosed);
    assert_eq!(
        calls,
        [Call::StopOutput, Call::AbortTurn, Call::CloseAudio,]
    );
    assert_eq!(
        rig.ports.published.last().map(|s| s.phase),
        Some(Phase::Off)
    );
}

#[test]
fn a_stop_word_with_nothing_running_keeps_listening() {
    let mut rig = Rig::new();
    rig.ports.tones_off = true;
    assert_eq!(
        rig.on(Input::SwitchOn),
        [Call::Tone(ToneId::Listening), Call::Listen(1)]
    );
    assert_eq!(
        rig.heard(1, "Stopp"),
        [Call::StopListening, Call::Listen(2)]
    );
    assert_eq!(rig.phase(), Phase::FollowUp);
}

#[test]
fn ending_a_running_round_aborts_it() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Erzähl mir was");
    assert_eq!(
        rig.on(Input::End),
        [Call::AbortTurn, Call::Tone(ToneId::ConversationEnd)]
    );
    assert!(rig.core.state().conversation.is_none());
    assert_eq!(rig.wake_up(), [Call::CloseAudio]);
}
