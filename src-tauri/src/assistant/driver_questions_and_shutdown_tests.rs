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
    let calls = rig.turn(1, Output::Event(Event::QuestionResolved("q1".to_owned())));
    assert_eq!(
        calls,
        [Call::StopListening, Call::Listen(3)],
        "haex listens on while the round runs (operator 2026-11-06)"
    );
    assert_eq!(rig.phase(), Phase::Thinking);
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
