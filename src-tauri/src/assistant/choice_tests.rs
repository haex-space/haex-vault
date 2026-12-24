//! Spec 066 T088: ordinals, names and attributes choose an option in every spoken language, and
//! whatever does not name exactly one option chooses none.

use serde_json::{json, Value};
use uuid::Uuid;

use super::choice::{Heard, Offer, Request};
use super::lexicon;
use crate::chat::choices::ChoiceAnswer;

fn offer(field: Option<&str>, options: Value) -> Offer {
    let request: Request = serde_json::from_value(json!({
        "requestId": Uuid::new_v4(),
        "threadId": Uuid::new_v4(),
        "toolName": "ask_user",
        "question": field.is_none().then_some("Welche meinst du?"),
        "field": field,
        "value": field.map_or("", |_| "haex"),
        "options": options,
    }))
    .expect("a choice request");
    Offer::from(request)
}

fn named(field: Option<&str>, labels: &[&str]) -> Offer {
    let options: Vec<Value> = labels
        .iter()
        .map(|label| json!({ "value": format!("#{label}"), "label": label }))
        .collect();
    offer(field, Value::Array(options))
}

/// The agent's own question.
fn asked(labels: &[&str]) -> Offer {
    named(None, labels)
}

fn picks(label: &str) -> Heard {
    Heard::Answer(ChoiceAnswer::Option {
        value: format!("#{label}"),
    })
}

fn words(text: &str) -> Heard {
    Heard::Answer(ChoiceAnswer::Text {
        text: text.to_owned(),
    })
}

const DECLINED: Heard = Heard::Answer(ChoiceAnswer::Cancel);
const TWO: [&str; 2] = ["Quartal", "Roadmap"];
const THREE: [&str; 3] = ["Quartal", "Roadmap", "Budget"];

#[test]
fn an_ordinal_chooses_in_every_language() {
    let offer = asked(&THREE);
    for (language, first, second, last) in [
        (
            "de",
            "Die erste, bitte.",
            "Ich nehme die zweite",
            "Die letzte",
        ),
        (
            "en",
            "The first one, please",
            "The second one.",
            "The last one",
        ),
        ("fr", "Le premier", "Je prends la deuxième", "La dernière"),
        ("es", "La primera, por favor", "La segunda", "El último"),
        ("it", "La prima", "Prendo la seconda", "L'ultima"),
        ("pt", "O primeiro", "Quero a segunda", "A última"),
    ] {
        assert_eq!(offer.hear(language, first), picks("Quartal"), "{language}");
        assert_eq!(offer.hear(language, second), picks("Roadmap"), "{language}");
        assert_eq!(offer.hear(language, last), picks("Budget"), "{language}");
    }
}

#[test]
fn a_number_or_a_yes_before_it_chooses_too() {
    let offer = asked(&THREE);
    for text in [
        "2",
        "zwei",
        "Nummer zwei",
        "Ja, die zweite.",
        "Option 2 bitte",
    ] {
        assert_eq!(offer.hear("de", text), picks("Roadmap"), "{text}");
    }
    assert_eq!(offer.hear("en", "number one"), picks("Quartal"));
    assert_eq!(offer.hear("en", "one"), picks("Quartal"));
}

#[test]
fn a_name_or_an_attribute_chooses() {
    let offer = asked(&["Quartal vom Montag", "Quartal vom Dienstag", "Roadmap"]);
    assert_eq!(offer.hear("de", "Roadmap"), picks("Roadmap"));
    assert_eq!(offer.hear("de", "Die Roadmap, bitte"), picks("Roadmap"));
    assert_eq!(
        offer.hear("de", "die von Montag"),
        picks("Quartal vom Montag")
    );
    assert_eq!(
        asked(&["Report from Monday", "Report from Friday"]).hear("en", "The one from Friday"),
        picks("Report from Friday")
    );
    assert_eq!(
        asked(&["Quartalsbericht", "Roadmap"]).hear("de", "das Quartal"),
        picks("Quartalsbericht")
    );
    assert_eq!(
        asked(&["Quartal", "Quartal alt"]).hear("de", "das Quartal"),
        picks("Quartal"),
        "a whole name wins over a longer one"
    );
}

#[test]
fn an_article_shortened_onto_the_name_is_no_part_of_it() {
    let offer = asked(&["L'équipe", "Le budget"]);
    assert_eq!(offer.hear("fr", "équipe"), picks("L'équipe"));
    assert_eq!(
        asked(&["Équipe", "Budget"]).hear("fr", "L’équipe, s'il te plaît"),
        picks("Équipe")
    );
    assert_eq!(
        asked(&["Réunion d'équipe", "Budget"]).hear("fr", "l'équipe"),
        picks("Réunion d'équipe")
    );
    assert_eq!(
        asked(&["Budget"]).hear("fr", "D'accord"),
        picks("Budget"),
        "a yes keeps its elision"
    );
    assert_eq!(
        asked(&["Agenda", "Ufficio"]).hear("it", "quella dell'ufficio"),
        picks("Ufficio")
    );
}

#[test]
fn a_name_said_as_a_question_chooses_none() {
    let action = named(Some("appId"), &["Quartal", "Roadmap"]);
    assert_eq!(action.hear("de", "Roadmap?"), Heard::Unclear);
    assert_eq!(asked(&TWO).hear("de", "Roadmap?"), words("Roadmap?"));
    assert_eq!(
        asked(&["Wer kommt?", "Roadmap"]).hear("de", "Wer kommt?"),
        picks("Wer kommt?")
    );
}

#[test]
fn an_attribute_of_several_options_narrows_them_down() {
    let offer = asked(&[
        "Quartal Montag",
        "Quartal Dienstag",
        "Roadmap Montag",
        "Budget Montag",
        "Notizen",
    ]);
    let text = offer.text("de");
    assert!(text.contains("5 Möglichkeiten"), "{text}");
    assert!(!text.contains("Roadmap"), "{text}");
    let Heard::Narrowed(fewer) = offer.hear("de", "das Quartal") else {
        panic!("two options fit");
    };
    assert_eq!(
        fewer.text("de"),
        "Welche meinst du? Erstens: Quartal Montag. Zweitens: Quartal Dienstag."
    );
    assert_eq!(fewer.hear("de", "die zweite"), picks("Quartal Dienstag"));
    // What fits every option says nothing.
    assert_eq!(fewer.hear("de", "das Quartal"), words("das Quartal"));
}

#[test]
fn a_position_among_options_haex_did_not_read_out_chooses_none() {
    let offer = asked(&["A1", "B1", "C1", "D1"]);
    assert_eq!(offer.hear("de", "die zweite"), words("die zweite"));
}

#[test]
fn what_does_not_name_exactly_one_option_chooses_none() {
    let offer = asked(&THREE);
    for text in [
        "Die zweite nicht",
        "Nein, die zweite",
        "Nicht die erste, die zweite",
        "Die erste oder die zweite",
        "Die erste und die zweite",
        "Vielleicht die zweite",
        "Ist die zweite von heute?",
        "Alle außer Roadmap",
        "Kein Budget",
        "Die vierte",
        "Quartal und Roadmap",
        "Erzähl mir mehr über Roadmap",
        "Ja",
        "Die",
    ] {
        assert_eq!(offer.hear("de", text), words(text), "{text}");
    }
    for (language, text) in [
        ("en", "Wait a second"),
        ("en", "One second"),
        ("fr", "Une seconde"),
        ("es", "Un segundo"),
        ("it", "Un secondo"),
        ("pt", "Um segundo"),
        ("pt", "A de segunda"),
    ] {
        assert_eq!(offer.hear(language, text), words(text), "{text}");
    }
}

#[test]
fn a_number_in_the_name_of_another_option_chooses_none() {
    let offer = asked(&["Um 2 Uhr", "Um 3 Uhr"]);
    assert_eq!(offer.hear("de", "zwei"), words("zwei"));
    assert_eq!(offer.hear("de", "die erste"), picks("Um 2 Uhr"));
}

#[test]
fn a_no_declines_or_chooses_the_option_that_says_no() {
    for (language, text) in [
        ("de", "Nein, danke."),
        ("en", "No, thanks"),
        ("fr", "Non, merci"),
        ("es", "No, gracias"),
        ("it", "No, grazie"),
        ("pt", "Não, obrigado"),
    ] {
        assert_eq!(asked(&TWO).hear(language, text), DECLINED, "{text}");
    }
    let suggestion = asked(&["Ja, anlegen", "Nein"]);
    assert_eq!(suggestion.hear("de", "Nein, danke"), picks("Nein"));
    assert_eq!(suggestion.hear("de", "Ja, gerne"), picks("Ja, anlegen"));
    assert_eq!(
        asked(&TWO).hear("de", "Nein, mach das am Samstag"),
        words("Nein, mach das am Samstag"),
        "more than a no goes to the agent"
    );
}

#[test]
fn an_approved_action_runs_only_with_an_option_that_was_named() {
    let offer = named(Some("appId"), &["haex-mail", "haex-notes"]);
    assert_eq!(
        offer.text("de"),
        "Ich habe „haex“ nicht eindeutig gefunden. Erstens: haex-mail. Zweitens: haex-notes."
    );
    assert_eq!(offer.hear("de", "Die mit Mail"), picks("haex-mail"));
    assert_eq!(offer.hear("de", "Was gibt es denn"), Heard::Unclear);
    assert_eq!(offer.hear("de", "Nein"), DECLINED);

    let single = named(Some("appId"), &["haex-mail"]);
    assert!(single.text("de").ends_with("Meinst du haex-mail?"));
    assert_eq!(single.hear("de", "Ja, genau"), picks("haex-mail"));
    assert_eq!(single.hear("de", "Ja, aber später"), Heard::Unclear);

    let nothing = named(Some("appId"), &[]);
    assert!(nothing.text("de").ends_with("Wie heißt es genau?"));
    assert_eq!(nothing.hear("de", "Kalender"), words("Kalender"));
    for text in [
        "Nicht die Einstellungen",
        "Welche gibt es denn?",
        "Kalender?",
        "Ja, genau",
        "Die bitte",
        "Ähm, bitte",
        "Ähm, ja",
        // A no that names no position: "lass" is no negation word, but it is a no.
        "Lass es lieber",
    ] {
        assert_eq!(nothing.hear("de", text), Heard::Unclear, "{text}");
    }
    assert_eq!(nothing.hear("en", "Never mind that"), Heard::Unclear);
    assert_eq!(nothing.hear("de", "Ähm, Kalender"), words("Ähm, Kalender"));
    assert_eq!(nothing.hear("de", "Nein, danke"), DECLINED);
}

/// "i'll take" and "i'll" overlap: trying every combination would take longer than the test run.
#[test]
fn a_long_answer_of_overlapping_words_is_understood_at_once() {
    let text = format!("no {}x", "i'll take ".repeat(60));
    assert_eq!(asked(&TWO).hear("en", &text), words(&text));
}

#[test]
fn an_unavailable_option_is_neither_read_out_nor_chosen() {
    let offer = offer(
        Some("appId"),
        json!([
            { "value": "#a", "label": "Alpha", "unavailable": "nicht geladen" },
            { "value": "#b", "label": "Beta" },
            { "value": "#c", "label": "Gamma" },
        ]),
    );
    assert!(!offer.text("de").contains("Alpha"));
    assert_eq!(offer.hear("de", "Alpha"), Heard::Unclear);
    // The position counts what haex read out.
    assert_eq!(
        offer.hear("de", "die erste"),
        Heard::Answer(ChoiceAnswer::Option { value: "#b".into() })
    );
}

#[test]
fn an_option_is_read_with_at_most_twelve_words() {
    let long = "eins a b c d e f g h i j zwölf dreizehn";
    let text = asked(&[long, "Kurz."]).text("de");
    assert!(text.contains("j zwölf."), "{text}");
    assert!(!text.contains("dreizehn"), "{text}");
    assert!(text.ends_with("Zweitens: Kurz."), "{text}");
}

#[test]
fn no_phrase_names_two_positions() {
    for language in lexicon::languages() {
        let mut seen = std::collections::HashMap::new();
        for id in ["1", "2", "3", "4", "5", "last"] {
            for phrase in lexicon::lexicon().phrases(&format!("hear.ordinal.{id}"), language) {
                let before = seen.insert(phrase.clone(), id);
                assert_eq!(before, None, "{language}: {phrase:?}");
            }
        }
    }
}
