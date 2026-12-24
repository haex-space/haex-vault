//! The agent's questions with options, answered by voice (spec 066 US4).

use super::*;
use crate::assistant::choice::{Offer, Request};

/// haex asks which of `labels` is meant and listens for the answer; returns the listener.
fn choosing(field: Option<&str>, labels: &[&str]) -> (Rig, u64) {
    let options: Vec<_> = labels
        .iter()
        .map(|label| serde_json::json!({ "value": label, "label": label }))
        .collect();
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": Uuid::new_v4(),
        "question": "Welche?",
        "field": field,
        "options": options,
    }))
    .expect("a choice");
    let offer = Offer::from(request);
    let mut rig = Rig::new();
    rig.talk();
    rig.heard(1, "Schick die Präsentation");
    rig.turn(1, Output::Event(Event::ThreadStarted(Uuid::new_v4())));
    rig.turn(
        1,
        Output::Event(Event::Question(OpenQuestion {
            id: "q1".to_owned(),
            kind: QuestionKind::Choice,
            text: offer.text("de"),
            offer: Some(offer),
        })),
    );
    let listener = listening(&mut rig);
    (rig, listener)
}

fn chosen(calls: &[Call]) -> Option<&ChoiceAnswer> {
    calls.iter().find_map(|call| match call {
        Call::Choose(id, answer) if id == "q1" => Some(answer),
        _ => None,
    })
}

fn option(value: &str) -> ChoiceAnswer {
    ChoiceAnswer::Option {
        value: value.to_owned(),
    }
}

#[test]
fn a_spoken_ordinal_answers_and_the_transcript_says_so() {
    let (mut rig, listener) = choosing(None, &["Quartal", "Roadmap"]);
    let calls = rig.heard(listener, "Die zweite");
    assert_eq!(chosen(&calls), Some(&option("Roadmap")));
    assert_eq!(rig.phase(), Phase::Thinking);
    let kinds: Vec<_> = rig.ports.notes.iter().map(|(_, n)| &n.kind).collect();
    assert_eq!(
        kinds,
        [
            &EntryKind::Utterance,
            &EntryKind::ChoiceQuestion,
            &EntryKind::ChoiceAnswer
        ]
    );
    let answered = &rig.ports.notes[2].1;
    assert_eq!(answered.ref_id.as_deref(), Some("q1"));
    assert_eq!(answered.outcome, Some(Outcome::Open));
    rig.on(Input::ChoiceAnswered {
        id: "q1".to_owned(),
        declined: false,
    });
    assert_eq!(rig.ports.settled, [("q1".to_owned(), Outcome::Answered)]);
}

#[test]
fn an_attribute_of_several_options_asks_again_with_fewer() {
    let labels = ["Quartal Montag", "Quartal Dienstag", "Roadmap", "Budget"];
    let (mut rig, listener) = choosing(None, &labels);
    let calls = rig.heard(listener, "Das Quartal");
    assert_eq!(chosen(&calls), None);
    let again = "Welche? Erstens: Quartal Montag. Zweitens: Quartal Dienstag.";
    assert!(calls.contains(&Call::Say(again.to_owned())), "{calls:?}");
    let listener = listening(&mut rig);
    let calls = rig.heard(listener, "Die erste");
    assert_eq!(chosen(&calls), Some(&option("Quartal Montag")));
}

#[test]
fn an_action_gets_no_words_that_name_no_option() {
    let (mut rig, listener) = choosing(Some("appId"), &["Mail", "Notizen"]);
    let calls = rig.heard(listener, "Was gibt es denn");
    assert_eq!(chosen(&calls), None);
    assert!(calls.contains(&Call::Say(phrases::which_choice("de"))));
    let listener = listening(&mut rig);
    let calls = rig.heard(listener, "Keine Ahnung");
    assert_eq!(chosen(&calls), Some(&ChoiceAnswer::Cancel));
    assert!(calls.contains(&Call::Say(phrases::no_choice("de"))));
}

#[test]
fn silence_leaves_a_choice_open() {
    let (mut rig, listener) = choosing(None, &["Quartal", "Roadmap"]);
    let calls = rig.heard(listener, "");
    assert_eq!(chosen(&calls), None);
    assert_eq!(rig.phase(), Phase::AwaitingAnswer);
}

#[test]
fn a_choice_answered_in_the_window_lets_the_round_go_on() {
    let (mut rig, listener) = choosing(None, &["Quartal", "Roadmap"]);
    rig.on(Input::ChoiceAnswered {
        id: "q1".to_owned(),
        declined: true,
    });
    assert_eq!(rig.phase(), Phase::Thinking);
    assert_eq!(rig.ports.settled, [("q1".to_owned(), Outcome::Declined)]);
    assert!(
        rig.heard(listener, "Die zweite").is_empty(),
        "that listener is stopped"
    );
}
