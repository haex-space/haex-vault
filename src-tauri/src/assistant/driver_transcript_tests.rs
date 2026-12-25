//! The notes the driver writes to the thread, their order, the spoken position and the speed measurement.

use super::*;

#[test]
fn notes_wait_for_the_thread_and_keep_their_order() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "äh");
    rig.on(Input::Played(1));
    rig.wake_up();
    rig.heard(2, "Wie wird das Wetter?");
    assert!(rig.ports.notes.is_empty(), "no thread yet");
    let thread = Uuid::new_v4();
    rig.turn(1, Output::Event(Event::ThreadStarted(thread)));
    rig.turn(1, FIRST);
    rig.turn(1, say("Morgen regnet es."));
    rig.turn(1, say("Nimm einen Schirm mit."));
    rig.turn(1, ENDED);
    assert_eq!(
        rig.ports.notes.len(),
        3,
        "the answer is noted once it has sounded"
    );
    rig.on(Input::Played(3));
    assert_eq!(
        notes(&rig),
        [
            (
                thread,
                Speaker::User,
                EntryKind::NotUnderstood,
                "äh".to_owned(),
                None
            ),
            (
                thread,
                Speaker::Haex,
                EntryKind::Announcement,
                phrases::repeat("de"),
                None
            ),
            (
                thread,
                Speaker::User,
                EntryKind::Utterance,
                "Wie wird das Wetter?".to_owned(),
                None
            ),
            (
                thread,
                Speaker::Haex,
                EntryKind::Answer,
                "Morgen regnet es. Nimm einen Schirm mit.".to_owned(),
                None
            ),
        ]
    );
}

#[test]
fn a_conversation_without_a_request_leaves_no_transcript() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "");
    rig.on(Input::Played(1));
    rig.wake_up();
    rig.heard(2, "Pause");
    rig.on(Input::Played(2));
    rig.wake_up();
    assert!(!rig.core.is_open());
    assert!(rig.ports.notes.is_empty());

    // The next conversation starts without the notes of the last one.
    rig.talk();
    rig.heard(3, "Hallo");
    rig.turn(1, Output::Event(Event::ThreadStarted(Uuid::new_v4())));
    assert_eq!(rig.ports.notes.len(), 1);
}

#[test]
fn an_interrupted_answer_keeps_its_full_text_and_how_far_it_was_spoken() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Lies mir die Mail vor");
    let thread = Uuid::new_v4();
    rig.turn(1, Output::Event(Event::ThreadStarted(thread)));
    rig.turn(1, FIRST);
    rig.turn(1, say("Hallo Jonas."));
    rig.turn(1, say("Das Treffen fällt aus."));
    rig.on(Input::Played(1));
    rig.on(Input::SwitchOff);
    let (_, answer) = rig.ports.notes.last().expect("answer noted");
    assert_eq!(answer.kind, EntryKind::Answer);
    assert_eq!(answer.text, "Hallo Jonas. Das Treffen fällt aus.");
    assert_eq!(
        answer.spoken_until,
        Some("Hallo Jonas.".chars().count() as i64)
    );
}

#[test]
fn a_muted_answer_is_noted_as_not_spoken() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Was steht an?");
    rig.turn(1, Output::Event(Event::ThreadStarted(Uuid::new_v4())));
    rig.on(Input::Mute(true));
    rig.turn(1, FIRST);
    rig.turn(1, say("Zwei Termine."));
    rig.turn(1, ENDED);
    let (_, answer) = rig.ports.notes.last().expect("answer noted");
    assert_eq!(answer.text, "Zwei Termine.");
    assert_eq!(answer.spoken_until, Some(0));
}

#[test]
fn the_closing_and_the_goodbye_go_to_the_thread_that_ended() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Wie spät ist es?");
    let thread = Uuid::new_v4();
    rig.turn(1, Output::Event(Event::ThreadStarted(thread)));
    rig.turn(1, ENDED);
    rig.wake_up();
    rig.heard(2, "Danke, das war's");
    let kinds: Vec<_> = notes(&rig)
        .into_iter()
        .map(|(t, speaker, kind, _, _)| (t, speaker, kind))
        .collect();
    assert_eq!(
        kinds,
        [
            (thread, Speaker::User, EntryKind::Utterance),
            (thread, Speaker::User, EntryKind::Closing),
            (thread, Speaker::Haex, EntryKind::Announcement),
        ]
    );
}

#[test]
fn a_spoken_question_and_its_answer_are_noted_with_their_id() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Schick die Mail");
    rig.turn(1, Output::Event(Event::ThreadStarted(Uuid::new_v4())));
    rig.turn(
        1,
        Output::Event(Event::Question(OpenQuestion {
            id: "q1".to_owned(),
            kind: QuestionKind::Approval,
            text: "mail.send".to_owned(),
            offer: None,
        })),
    );
    rig.on(Input::Played(1));
    rig.wake_up();
    rig.heard(2, "Ja");
    let asked = &rig.ports.notes[1].1;
    assert_eq!(asked.kind, EntryKind::ApprovalQuestion);
    assert_eq!(asked.outcome, Some(Outcome::Open));
    assert_eq!(asked.ref_id.as_deref(), Some("q1"));
    let answered = &rig.ports.notes[2].1;
    assert_eq!(answered.kind, EntryKind::ApprovalAnswer);
    assert_eq!(answered.text, "Ja");
    assert_eq!(answered.ref_id.as_deref(), Some("q1"));
    // What counts is the decision that reached the step, not what haex heard.
    assert_eq!(answered.outcome, Some(Outcome::Open));
    rig.on(Input::ApprovalDecided {
        id: "q1".to_owned(),
        allow: true,
    });
    assert_eq!(rig.ports.settled, [("q1".to_owned(), Outcome::Approved)]);
}

#[test]
fn a_question_decided_before_the_thread_exists_is_noted_with_its_outcome() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Schick die Mail");
    rig.turn(
        1,
        Output::Event(Event::Question(OpenQuestion {
            id: "q1".to_owned(),
            kind: QuestionKind::Approval,
            text: "mail.send".to_owned(),
            offer: None,
        })),
    );
    rig.on(Input::ApprovalDecided {
        id: "q1".to_owned(),
        allow: false,
    });
    rig.turn(1, Output::Event(Event::ThreadStarted(Uuid::new_v4())));
    assert_eq!(rig.ports.notes[1].1.kind, EntryKind::ApprovalQuestion);
    assert_eq!(rig.ports.notes[1].1.outcome, Some(Outcome::Declined));
}

/// Spec 081 FR-007: only the sentences of answers are measured, not questions or announcements.
#[test]
fn only_the_sentences_of_an_answer_go_to_the_speed_measurement() {
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Schick die Mail");
    rig.turn(1, Output::Event(Event::ThreadStarted(Uuid::new_v4())));
    rig.turn(
        1,
        Output::Event(Event::Question(OpenQuestion {
            id: "q1".to_owned(),
            kind: QuestionKind::Approval,
            text: "mail.send".to_owned(),
            offer: None,
        })),
    );
    assert!(
        rig.ports.answer_sentences.is_empty(),
        "a question is not an answer"
    );

    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Was steht an?");
    rig.turn(1, Output::Event(Event::ThreadStarted(Uuid::new_v4())));
    rig.turn(1, FIRST);
    rig.turn(1, say("Zwei Termine."));
    assert_eq!(rig.ports.answer_sentences, ["Zwei Termine."]);
}
