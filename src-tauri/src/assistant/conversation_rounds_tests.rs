//! How a conversation switches on and off and how a round moves through listening, thinking, speaking and follow-up, including the phases shown in the window.

use super::*;

#[test]
fn switching_on_and_off() {
    let mut run = Run::new();
    assert_eq!(run.phase(), Phase::Off);
    assert!(
        run.send(Event::Wake, 0).is_empty(),
        "nothing listens while off"
    );
    assert_eq!(run.send(Event::SwitchOn, 0), [Effect::Tone(ToneId::ModeOn)]);
    assert_eq!(run.phase(), Phase::Ready);
    assert!(run.send(Event::SwitchOn, 1).is_empty());
    assert_eq!(
        run.send(Event::SwitchOff, 2),
        [Effect::Tone(ToneId::ModeOff)]
    );
    assert_eq!(run.phase(), Phase::Off);
}

#[test]
fn a_round_goes_through_listening_thinking_speaking_and_follow_up_until_paused() {
    let mut run = Run::new();
    run.send(Event::SwitchOn, 0);
    assert_eq!(
        run.send(Event::Wake, 100),
        [Effect::Tone(ToneId::Listening), Effect::Listen]
    );
    assert_eq!(run.phase(), Phase::Listening);

    assert_eq!(
        run.send(request("Wie wird das Wetter?"), 2_000),
        [
            Effect::Tone(ToneId::Understood),
            Effect::Listen,
            Effect::StartTurn {
                thread_id: None,
                text: "Wie wird das Wetter?".to_owned()
            },
        ]
    );
    assert_eq!(run.phase(), Phase::Thinking);
    let thread = Uuid::new_v4();
    run.send(Event::ThreadStarted(thread), 2_010);

    assert_eq!(
        run.send(Event::FirstWords, 3_000),
        [Effect::StopListening, Effect::SpeakAnswer]
    );
    assert_eq!(run.phase(), Phase::Speaking);
    assert!(
        run.send(Event::FirstWords, 3_200).is_empty(),
        "already speaking"
    );
    assert!(
        run.send(Event::TurnEnded, 3_500).is_empty(),
        "still speaking"
    );
    assert_eq!(run.phase(), Phase::Speaking);

    assert_eq!(run.send(Event::OutputDone, 5_000), [Effect::Listen]);
    assert_eq!(run.phase(), Phase::FollowUp);
    assert_eq!(run.state.next_deadline(), None, "no time limit");
    assert!(
        run.send(Event::Tick, HOUR).is_empty(),
        "silence ends nothing"
    );
    assert_eq!(run.phase(), Phase::FollowUp);

    assert_eq!(
        run.send(pause(), HOUR + 1),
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
}

#[test]
fn an_utterance_after_any_silence_is_the_next_round_of_the_same_thread() {
    let (mut run, thread) = Run::answered(1_000);
    let effects = run.send(request("Und am Wochenende?"), HOUR);
    assert!(effects.contains(&Effect::StartTurn {
        thread_id: Some(thread),
        text: "Und am Wochenende?".to_owned()
    }));
    assert_eq!(run.phase(), Phase::Thinking);
    assert_eq!(
        run.state.next_deadline(),
        Some(run.at(HOUR) + WORKING_AFTER)
    );
}

#[test]
fn a_wake_word_while_following_up_listens_again() {
    let (mut run, _) = Run::answered(1_000);
    assert_eq!(
        run.send(Event::Wake, 2_000),
        [Effect::Tone(ToneId::Listening), Effect::Listen]
    );
    assert_eq!(run.phase(), Phase::Listening);
    assert_eq!(run.state.next_deadline(), None);
}

#[test]
fn a_round_without_words_after_four_seconds_is_working_and_announces_progress() {
    let mut run = Run::asking(0);
    assert!(run.send(Event::Tick, 3_999).is_empty());
    assert_eq!(
        run.send(Event::Tick, 4_000),
        [
            Effect::Tone(ToneId::Working),
            Effect::Say(Line::Progress),
            Effect::Listen
        ]
    );
    assert_eq!(run.phase(), Phase::Working);
    assert!(run.send(Event::Tick, 9_000).is_empty(), "announced once");
    assert_eq!(
        run.send(Event::FirstWords, 9_500),
        [Effect::StopListening, Effect::SpeakAnswer]
    );
    assert_eq!(run.phase(), Phase::Speaking);
}

#[test]
fn a_round_that_ends_without_words_goes_to_the_follow_up_window() {
    let mut run = Run::asking(0);
    run.send(Event::Tick, 5_000);
    assert_eq!(run.send(Event::TurnEnded, 6_000), [Effect::Listen]);
    assert_eq!(run.phase(), Phase::FollowUp);
}

#[test]
fn output_that_ran_dry_before_the_turn_ended_closes_the_round_at_the_end() {
    let mut run = Run::asking(0);
    run.send(Event::FirstWords, 500);
    assert!(
        run.send(Event::OutputDone, 900).is_empty(),
        "the turn still runs"
    );
    assert_eq!(run.phase(), Phase::Speaking);
    assert!(
        run.send(Event::FirstWords, 1_200).is_empty(),
        "still the same answer"
    );
    run.send(Event::OutputDone, 1_500);
    assert_eq!(run.send(Event::TurnEnded, 2_000), [Effect::Listen]);
    assert_eq!(run.phase(), Phase::FollowUp);
}

#[test]
fn phases_go_to_the_window_in_camel_case() {
    let names: Vec<String> = [
        Phase::Off,
        Phase::Ready,
        Phase::Listening,
        Phase::Thinking,
        Phase::Working,
        Phase::Speaking,
        Phase::FollowUp,
        Phase::AwaitingAnswer,
    ]
    .iter()
    .map(|p| {
        serde_json::to_value(p)
            .expect("phase")
            .as_str()
            .expect("text")
            .to_owned()
    })
    .collect();
    assert_eq!(
        names,
        [
            "off",
            "ready",
            "listening",
            "thinking",
            "working",
            "speaking",
            "followUp",
            "awaitingAnswer"
        ]
    );
}
