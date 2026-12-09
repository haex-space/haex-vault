//! Pausing and muting the conversation and the tones played for them.

use super::*;

#[test]
fn a_pause_says_goodbye_and_switches_off_once_quiet() {
    let mut rig = Rig::new();
    rig.talk();
    assert_eq!(
        rig.heard(1, "Mach Pause"),
        [
            Call::StopListening,
            Call::Say(phrases::goodbye("de")),
            Call::Tone(ToneId::ConversationEnd),
        ]
    );
    assert!(rig.on(Input::Played(1)).is_empty(), "the tone still sounds");
    assert_eq!(rig.wake_up(), [Call::CloseAudio]);
    assert!(!rig.core.is_open());
    let last = rig.ports.published.last().expect("published");
    assert!(!last.enabled);
    assert_eq!(last.phase, Phase::Off);
    assert_eq!(rig.core.next_wakeup(), None);
}

#[test]
fn haex_listens_without_a_time_limit_and_switching_on_after_a_pause_continues_the_thread() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Wie spät ist es?");
    let thread = Uuid::new_v4();
    rig.turn(1, Output::Event(Event::ThreadStarted(thread)));
    rig.turn(1, FIRST);
    rig.turn(1, say("Zehn Uhr."));
    rig.turn(1, ENDED);
    rig.on(Input::Played(1));
    assert_eq!(rig.wake_up(), [Call::Listen(2)]);

    // An hour of silence ends nothing.
    assert_eq!(rig.core.next_wakeup(), None);
    rig.now += Duration::from_secs(3_600);
    assert!(rig.on(Input::Tick).is_empty());
    assert!(rig.core.is_open());

    let calls = rig.heard(2, "Danke, das war's");
    assert!(calls.contains(&Call::Tone(ToneId::ConversationEnd)));
    rig.on(Input::Played(2));
    assert_eq!(rig.wake_up(), [Call::CloseAudio]);

    // Switched on again within five minutes, the same thread goes on.
    rig.now += Duration::from_secs(60);
    let listener = rig.talk();
    assert_eq!(listener, 3);
    let calls = rig.heard(listener, "Und morgen?");
    assert!(calls.iter().any(|c| matches!(
        c,
        Call::StartTurn { thread_id: Some(t), .. } if *t == thread
    )));
}

#[test]
fn muted_the_answer_is_shown_instead_of_spoken() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Was steht heute an?");
    let calls = rig.on(Input::Mute(true));
    assert_eq!(calls, [Call::Tone(ToneId::Muted)]);
    assert!(rig.ports.published.last().expect("published").muted);
    assert!(rig.turn(1, FIRST).is_empty());
    assert!(
        rig.turn(1, say("Zwei Termine.")).is_empty(),
        "the window shows the answer"
    );
}
