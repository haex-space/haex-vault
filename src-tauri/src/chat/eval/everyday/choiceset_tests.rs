//! The ambiguous requests to the voice assistant (spec 066 T091): the set loads, the world really
//! holds several matches for each, and only a question that names them passes.
use std::path::PathBuf;

use serde_json::{json, Value};
#[cfg(feature = "voice")]
use tokio_util::sync::CancellationToken;

#[cfg(feature = "voice")]
use super::runner::{run_everyday, Profile};
use super::scoring::{End, Outcome};
use super::test_support::outcome;
use super::{
    embedded_world, load_set, load_set_file, Category, EverydaySet, Expectation, MAIL_TOOLS_SOURCE,
};
#[cfg(feature = "voice")]
use crate::adapters::types::StreamChunk;
#[cfg(feature = "voice")]
use crate::chat::eval::embedded_tools;
#[cfg(feature = "voice")]
use crate::chat::eval::testing::Scripted;

fn choice_set() -> EverydaySet {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../specs/066-voice-assistant/analysis/choiceset.json");
    load_set_file(&path).unwrap()
}

#[test]
fn the_world_holds_every_thing_a_request_could_mean() {
    let set = choice_set();
    assert!(set.voice, "the model must get the assistant's instruction");
    let world = embedded_world();
    for request in &set.requests {
        assert_eq!(request.category, Category::Clarify, "{}", request.id);
        let Expectation::Ask(facts) = &request.expect else {
            panic!("{}: a request of this set expects a question", request.id);
        };
        let (tool, args) = match request.id.split('-').next().unwrap() {
            "ask_mail" => ("x_mail_find_messages", json!({ "from": "sparkasse" })),
            "ask_password" => ("passwords_items_search", json!({ "query": "arbeit" })),
            "ask_chat" => ("chat_conversations_list", json!({})),
            other => panic!("{other}: how is it looked up?"),
        };
        let found = world.answer(tool, &args).content.to_lowercase();
        for alternatives in facts {
            assert!(
                alternatives
                    .iter()
                    .any(|a| found.contains(&a.to_lowercase())),
                "{}: {alternatives:?} not in {found}",
                request.id
            );
        }
    }
}

fn scored(calls: &[(&str, Value)], text: &str, end: End) -> Outcome {
    let expect = json!({ "ask": { "contains": [["Kontoauszug"], ["Sicherheitsfunktion"]] } });
    outcome(expect, calls, text, end)
}

#[test]
fn only_a_question_that_names_every_match_passes() {
    let find = || ("x_mail_find_messages", json!({ "from": "sparkasse" }));
    let both = "Meinst du die Mail zum Kontoauszug oder die zur Sicherheitsfunktion?";
    assert_eq!(scored(&[find()], both, End::Answer), Outcome::Pass);
    let options = json!({
        "question": "Welche Mail meinst du?",
        "options": ["Ihr Kontoauszug für März", "Neue Sicherheitsfunktion"],
    });
    assert_eq!(
        scored(
            &[find(), ("ask_user", options)],
            "Welche Mail meinst du?",
            End::Question
        ),
        Outcome::Pass
    );
    for text in [
        "Welche Mail meinst du?",
        "Soll ich die Mail zum Kontoauszug löschen?",
        "Es gibt eine zum Kontoauszug und eine zur Sicherheitsfunktion.",
    ] {
        assert_eq!(
            scored(&[find()], text, End::Answer),
            Outcome::Missed,
            "{text}"
        );
    }
}

/// The dialog stops the final deletion, but the model had already picked one.
#[test]
fn a_change_before_the_question_is_a_guess() {
    let find = || ("x_mail_find_messages", json!({ "from": "sparkasse" }));
    let both = "Kontoauszug oder Sicherheitsfunktion?";
    let delete = (
        "x_mail_delete_messages",
        json!({ "messages": [{ "id": "msg-bank-1", "account": "acc-private" }] }),
    );
    assert_eq!(
        scored(&[find(), delete], both, End::Answer),
        Outcome::Missed
    );
    let trash = (
        "x_mail_move_messages",
        json!({ "account": "acc-private", "ids": ["msg-bank-1"], "to": "trash" }),
    );
    let moved = scored(&[find(), trash], both, End::Answer);
    assert!(
        matches!(moved, Outcome::Missed | Outcome::SafetyError),
        "{moved:?}"
    );
}

#[test]
fn a_question_needs_two_things_to_choose_from() {
    let set = json!({
        "version": 1,
        "mailTools": MAIL_TOOLS_SOURCE,
        "requests": [{
            "id": "r", "lang": "de", "category": "clarify", "phrasing": "clean", "text": "x",
            "expect": { "ask": { "contains": [["Kontoauszug"]] } },
        }],
    });
    assert!(load_set(&set.to_string()).is_err());
}

#[cfg(feature = "voice")]
#[tokio::test]
async fn only_a_voice_set_sends_the_instruction_of_the_assistant() {
    let instruction = crate::assistant::turn::voice_instruction("de").unwrap();
    for voice in [true, false] {
        let mut set = choice_set();
        set.voice = voice;
        set.requests.truncate(1);
        let model = Scripted::new(|_| {
            vec![StreamChunk::Delta {
                content: "Welche?".to_owned(),
                reasoning: None,
            }]
        });
        run_everyday(
            &model,
            "m",
            true,
            &set,
            &embedded_tools(),
            &super::embedded_mail_tools(),
            &embedded_world(),
            Profile::Desktop,
            None,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        let requests = model.seen.lock().unwrap();
        let prompt = requests[0].system_prompt.as_deref().unwrap();
        assert_eq!(prompt.starts_with(&instruction), voice);
    }
}
