//! The continuation window, timing defaults, empty utterances and end phrases.

use super::*;

#[test]
fn continuation_reuses_the_thread_within_the_window() {
    let (mut run, thread) = Run::answered(1_000);
    let ended = 9_000;
    run.send(pause(), ended);
    assert_eq!(run.phase(), Phase::Ready);

    run.send(Event::Wake, ended + 5 * 60_000);
    let effects = run.send(request("Und morgen?"), ended + 5 * 60_000);
    assert!(effects.contains(&Effect::StartTurn {
        thread_id: Some(thread),
        text: "Und morgen?".to_owned()
    }));
}

#[test]
fn after_the_continuation_window_a_new_conversation_begins() {
    let (mut run, _) = Run::answered(1_000);
    let ended = 9_000;
    run.send(pause(), ended);
    run.send(Event::Wake, ended + 5 * 60_000 + 1);
    let effects = run.send(request("Und morgen?"), ended + 5 * 60_000 + 1);
    assert!(effects.contains(&Effect::StartTurn {
        thread_id: None,
        text: "Und morgen?".to_owned()
    }));
}

#[test]
fn a_continuation_window_of_zero_never_continues() {
    let mut run = Run::with(Timing::from_prefs(Some(0)));
    run.send(Event::SwitchOn, 0);
    run.send(Event::Wake, 0);
    run.send(request("Hallo"), 0);
    run.send(Event::ThreadStarted(Uuid::new_v4()), 1);
    run.send(Event::EndConversation, 2);
    run.send(Event::Wake, 2);
    assert_eq!(
        run.state.conversation.as_ref().and_then(|c| c.thread_id),
        None
    );
}

#[test]
fn timing_takes_defaults_and_clamps() {
    let default = Timing::default();
    assert_eq!(default.continue_for, Duration::from_secs(5 * 60));
    assert_eq!(Timing::from_prefs(Some(-4)).continue_for, Duration::ZERO);
    assert_eq!(
        Timing::from_prefs(Some(999)).continue_for,
        Duration::from_secs(60 * 60)
    );
}

#[test]
fn an_empty_utterance_asks_to_repeat_and_leaves_no_thread() {
    let mut run = Run::new();
    run.send(Event::SwitchOn, 0);
    run.send(Event::Wake, 0);
    assert_eq!(
        run.send(Event::Utterance(Utterance::Empty), 3_000),
        [
            Effect::Tone(ToneId::NotUnderstood),
            Effect::Say(Line::Repeat),
            Effect::Listen,
        ]
    );
    assert_eq!(run.phase(), Phase::FollowUp);
    assert!(run.send(Event::Tick, HOUR).is_empty());
    assert_eq!(
        run.send(pause(), HOUR + 1),
        [
            Effect::StopListening,
            Effect::Ended { thread_id: None },
            Effect::Say(Line::Goodbye),
            Effect::Tone(ToneId::ConversationEnd),
        ]
    );
    assert_eq!(run.state.last_ended, None);
}

#[test]
fn an_end_phrase_says_goodbye_and_ends() {
    let (mut run, thread) = Run::answered(1_000);
    assert_eq!(
        run.send(Event::Utterance(Utterance::End), 2_000),
        [
            Effect::StopListening,
            Effect::Ended {
                thread_id: Some(thread)
            },
            Effect::Say(Line::Goodbye),
            Effect::Tone(ToneId::ConversationEnd),
        ]
    );
    assert_eq!(run.phase(), Phase::Ready);
    assert_eq!(run.state.last_ended, Some((thread, run.at(2_000))));
}
