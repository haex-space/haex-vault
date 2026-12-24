//! Muting, pausing, closing the vault and switching off during a conversation.

use super::*;

#[test]
fn muting_without_a_round_ends_the_conversation() {
    let (mut run, thread) = Run::answered(1_000);
    assert_eq!(
        run.send(Event::Mute(true), 2_000),
        [
            Effect::Tone(ToneId::Muted),
            Effect::StopListening,
            Effect::Ended {
                thread_id: Some(thread)
            },
        ]
    );
    assert_eq!(run.phase(), Phase::Ready);
    assert!(run.state.muted());
    assert!(
        run.send(Event::Wake, 3_000).is_empty(),
        "muted haex does not listen"
    );
}

#[test]
fn muted_with_a_round_shows_the_answer_and_listens_again_after_unmuting() {
    let mut run = Run::asking(0);
    run.send(Event::Mute(true), 500);
    assert_eq!(run.phase(), Phase::Thinking, "the round goes on");
    assert_eq!(run.send(Event::FirstWords, 1_000), [Effect::ShowAnswer]);
    assert!(run.send(Event::TurnEnded, 2_000).is_empty());
    assert_eq!(run.phase(), Phase::FollowUp);
    assert!(run.send(Event::Tick, 600_000).is_empty());

    assert_eq!(
        run.send(Event::Mute(false), 600_000),
        [Effect::Tone(ToneId::Unmuted), Effect::Listen]
    );
    assert_eq!(run.state.next_deadline(), None);
    assert!(run.send(Event::Tick, HOUR).is_empty());
    assert_eq!(run.phase(), Phase::FollowUp);
}

#[test]
fn muting_while_speaking_stops_the_output() {
    let mut run = Run::asking(0);
    run.send(Event::FirstWords, 500);
    let effects = run.send(Event::Mute(true), 900);
    assert!(effects.contains(&Effect::StopOutput));
    assert_eq!(run.phase(), Phase::Working);
}

#[test]
fn a_question_while_muted_is_only_shown_and_asked_once_unmuted() {
    let mut run = Run::asking(0);
    run.send(Event::Mute(true), 500);
    assert!(run.send(Event::Question(question("r1")), 1_000).is_empty());
    assert_eq!(run.phase(), Phase::AwaitingAnswer);
    // Nobody has heard it yet: haex asks before it listens for an answer.
    assert_eq!(
        run.send(Event::Mute(false), 5_000),
        [
            Effect::Tone(ToneId::Unmuted),
            Effect::Tone(ToneId::Question),
            Effect::AskQuestion("r1".to_owned()),
            Effect::Listen,
        ]
    );
    // From then on it is not repeated on its own.
    run.send(Event::Mute(true), 10_000);
    assert_eq!(
        run.send(Event::Mute(false), 15_000),
        [Effect::Tone(ToneId::Unmuted), Effect::Listen]
    );
    let effects = run.send(Event::Wake, 20_000);
    assert!(effects.contains(&Effect::AskQuestion("r1".to_owned())));
}

#[test]
fn a_question_cut_off_from_its_answer_by_muting_is_asked_once_unmuted() {
    let mut run = Run::asking(0);
    run.send(Event::FirstWords, 500);
    // It waits until the answer so far is spoken.
    assert!(run.send(Event::Question(question("r1")), 800).is_empty());
    run.send(Event::Mute(true), 900);
    assert_eq!(run.phase(), Phase::AwaitingAnswer);
    let effects = run.send(Event::Mute(false), 5_000);
    assert!(effects.contains(&Effect::AskQuestion("r1".to_owned())));
}

#[test]
fn a_question_while_paused_is_asked_when_the_pause_ends() {
    let mut run = Run::asking(0);
    run.send(Event::Pause(true), 500);
    run.send(Event::Question(question("r1")), 1_000);
    let effects = run.send(Event::Pause(false), 5_000);
    assert!(effects.contains(&Effect::AskQuestion("r1".to_owned())));
}

#[test]
fn pausing_holds_the_conversation_and_resuming_listens_again() {
    let mut run = Run::asking(0);
    run.send(Event::FirstWords, 500);
    run.send(Event::TurnEnded, 600);
    let effects = run.send(Event::Pause(true), 900);
    assert_eq!(effects, [Effect::StopListening, Effect::StopOutput]);
    assert!(run.state.paused());
    assert_eq!(run.phase(), Phase::FollowUp);
    assert!(run.send(Event::Tick, 600_000).is_empty());
    assert_eq!(run.send(Event::Pause(false), 600_000), [Effect::Listen]);
    assert_eq!(run.phase(), Phase::FollowUp);
}

#[test]
fn closing_the_vault_ends_everything_from_any_phase() {
    let mut run = Run::asking(0);
    run.send(Event::FirstWords, 500);
    assert_eq!(
        run.send(Event::VaultClosed, 900),
        [
            Effect::StopOutput,
            Effect::AbortTurn,
            Effect::StopListening,
            Effect::Ended { thread_id: None },
        ]
    );
    assert_eq!(run.phase(), Phase::Off);
}

#[test]
fn switching_off_mid_round_aborts_it() {
    let mut run = Run::asking(0);
    let effects = run.send(Event::SwitchOff, 900);
    assert_eq!(
        effects,
        [
            Effect::AbortTurn,
            Effect::StopListening,
            Effect::Ended { thread_id: None },
            Effect::Tone(ToneId::ModeOff),
        ]
    );
    assert_eq!(run.phase(), Phase::Off);
}
