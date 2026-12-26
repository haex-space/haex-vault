//! Switching the driver on and off and how a round starts, is spoken and discards stale output.

use super::*;

#[test]
fn switching_on_starts_a_conversation_and_listens_after_the_tone() {
    let mut rig = Rig::new();
    // Until the wake word, the listening tone stands for the mode tone.
    assert_eq!(rig.on(Input::SwitchOn), [Call::Tone(ToneId::Listening)]);
    assert!(rig.core.is_open());
    assert_eq!(rig.phase(), Phase::Listening);
    assert_eq!(
        rig.core.next_wakeup(),
        Some(rig.now + TONE),
        "listening waits for the tone"
    );
    assert_eq!(rig.wake_up(), [Call::Listen(1)]);
    let last = rig.ports.published.last().expect("published");
    assert!(last.enabled);
    assert_eq!(last.phase, Phase::Listening);
    assert!(
        rig.on(Input::SwitchOn).is_empty(),
        "on again changes nothing"
    );
}

#[test]
fn switching_off_aborts_the_round_and_closes_after_the_mode_tone() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Erzähl mir was");
    rig.turn(1, FIRST);
    rig.turn(1, say("Es war einmal."));
    assert_eq!(
        rig.on(Input::SwitchOff),
        [
            Call::StopOutput,
            Call::AbortTurn,
            Call::Tone(ToneId::ModeOff),
        ]
    );
    assert!(rig.core.is_open(), "the mode tone still sounds");
    assert!(rig.turn(1, say("Ende.")).is_empty(), "the round is gone");
    rig.on(Input::Played(1));
    assert_eq!(rig.wake_up(), [Call::CloseAudio]);
    let last = rig.ports.published.last().expect("published");
    assert!(!last.enabled);
    assert_eq!(last.phase, Phase::Off);
}

#[test]
fn a_request_starts_a_round_and_its_answer_is_spoken() {
    let mut rig = Rig::new();
    rig.talk();
    assert_eq!(
        rig.heard(1, "Wie wird das Wetter morgen?"),
        [
            Call::Tone(ToneId::Understood),
            Call::StopListening,
            Call::StartTurn {
                round: 1,
                thread_id: None,
                text: "Wie wird das Wetter morgen?".to_owned(),
                delegate_notice_due: true,
            },
        ]
    );
    let thread = Uuid::new_v4();
    rig.turn(1, Output::Event(Event::ThreadStarted(thread)));
    assert!(rig.turn(1, FIRST).is_empty());
    assert_eq!(rig.phase(), Phase::Speaking);
    assert_eq!(
        rig.turn(1, say("Morgen regnet es.")),
        [Call::Say("Morgen regnet es.".to_owned())]
    );
    assert!(rig.turn(1, ENDED).is_empty(), "still speaking");
    assert_eq!(rig.phase(), Phase::Speaking);

    // Once the sentence has sounded and the tone is over, haex listens for the follow-up.
    rig.on(Input::Played(1));
    assert_eq!(rig.phase(), Phase::FollowUp);
    let calls = rig.wake_up();
    assert_eq!(calls, [Call::Listen(2)]);
    assert_eq!(
        rig.core
            .state()
            .conversation
            .as_ref()
            .and_then(|c| c.thread_id),
        Some(thread)
    );

    // The follow-up continues the thread.
    let calls = rig.heard(2, "Und übermorgen?");
    assert!(calls.contains(&Call::StartTurn {
        round: 2,
        thread_id: Some(thread),
        text: "Und übermorgen?".to_owned(),
        delegate_notice_due: true,
    }));
}

#[test]
fn listening_waits_until_haex_has_finished_speaking() {
    let mut rig = Rig::new();
    rig.talk();
    // Nothing understandable: "Wie bitte?", and listening only after it.
    assert_eq!(
        rig.heard(1, ""),
        [
            Call::Tone(ToneId::NotUnderstood),
            Call::Say(phrases::repeat("de")),
            Call::StopListening,
        ]
    );
    rig.now += TONE;
    assert!(rig.on(Input::Tick).is_empty(), "the sentence still sounds");
    assert_eq!(rig.on(Input::Played(1)), [Call::Listen(2)]);
}

#[test]
fn utterances_of_a_stopped_listener_and_outputs_of_an_aborted_round_are_dropped() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Schreib eine Mail an Jonas");
    assert!(
        rig.heard(1, "noch etwas").is_empty(),
        "listener 1 was stopped"
    );
    rig.turn(1, FIRST);
    rig.turn(1, say("Ich schreibe die Mail."));

    // "Gespräch beenden" aborts the round; what it still sends is dropped.
    let calls = rig.on(Input::End);
    assert!(calls.contains(&Call::AbortTurn));
    assert!(calls.contains(&Call::StopOutput));
    assert!(rig.turn(1, say("An Jonas.")).is_empty());
    assert!(rig.turn(1, ENDED).is_empty());
}

#[test]
fn speech_that_outlasts_a_tone_does_not_wake_the_driver_in_the_past() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Erzähl mir was");
    rig.turn(1, FIRST);
    rig.turn(1, say("Es war einmal."));
    rig.on(Input::SwitchOff);
    rig.now += TONE * 2;
    rig.on(Input::Tick);
    assert!(
        rig.core.next_wakeup().is_none_or(|at| at > rig.now),
        "only the end of the speech is waited for"
    );
}
