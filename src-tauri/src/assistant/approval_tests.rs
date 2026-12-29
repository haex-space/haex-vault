//! Spec 066 T076, T077: what a spoken answer to an approval means, and how haex asks for one.

use serde_json::{json, Value};
use uuid::Uuid;

use super::approval::{classify, question, Reply, Request, ToolFacts};
use super::lexicon;
use crate::chat::tools::action_tool::ActionTitles;

#[test]
fn a_clear_yes_is_consent_in_every_language() {
    for (language, texts) in [
        (
            "de",
            ["Ja.", "Ja, mach das.", "Okay", "Klar, mach mal bitte"],
        ),
        ("en", ["Yes.", "Yes, please", "Go ahead", "Sure, do it"]),
        ("fr", ["Oui.", "Oui, vas-y", "D'accord", "Bien sûr"]),
        ("es", ["Sí.", "Sí, hazlo", "Vale", "Claro"]),
        ("it", ["Sì.", "Sì, procedi", "Va bene", "Certo"]),
        ("pt", ["Sim.", "Sim, pode fazer", "Claro", "Com certeza"]),
    ] {
        for text in texts {
            assert_eq!(classify(language, text), Reply::Yes, "{language}: {text}");
        }
    }
}

#[test]
fn a_refusal_is_a_no_in_every_language() {
    for (language, texts) in [
        ("de", ["Nein, lass das", "Nicht", "Lieber nicht", "Lass es"]),
        ("en", ["No.", "Don't do it", "Not now", "Never mind"]),
        (
            "fr",
            ["Non.", "Pas maintenant", "Surtout pas", "Laisse tomber"],
        ),
        ("es", ["No.", "Mejor no", "Ahora no", "Déjalo"]),
        ("it", ["No.", "Meglio di no", "Non ora", "Lascia perdere"]),
        ("pt", ["Não.", "Melhor não", "Agora não", "Deixa pra lá"]),
    ] {
        for text in texts {
            assert_eq!(classify(language, text), Reply::No, "{language}: {text}");
        }
    }
}

#[test]
fn a_yes_with_a_condition_a_doubt_or_a_question_is_unclear() {
    for (language, text) in [
        ("de", "Ja, aber nicht an Jonas"),
        ("de", "Ja, nein, doch nicht"),
        ("de", "Okay, was steht da drin"),
        ("de", "Ja?"),
        ("de", "Ja, mach das lieber morgen"),
        ("de", "Wie wird das Wetter"),
        ("de", "Ja, nach dem Essen"),
        ("de", "Ja, brich das ab"),
        ("en", "Yes, cancel that"),
        ("en", "Yes, after lunch"),
        ("de", "Ja ich habe gestern noch mit Anna darüber gesprochen"),
        ("en", "Yes, but only the first one"),
        ("fr", "Oui, mais pas à Jonas"),
        ("es", "Claro que no"),
        ("it", "Sì, ma non a Jonas"),
        ("pt", "Sim, mas só o primeiro"),
        ("de", ""),
    ] {
        assert_eq!(
            classify(language, text),
            Reply::Unclear,
            "{language}: {text}"
        );
    }
}

fn request(more: Value) -> Request {
    let mut payload = json!({
        "requestId": Uuid::new_v4(),
        "toolName": "mail_send",
        "toolInput": {},
        "riskClass": "change",
        "toolSource": "action"
    });
    for (key, value) in more.as_object().expect("an object") {
        payload[key] = value.clone();
    }
    serde_json::from_value(payload).expect("a request")
}

fn send_mail() -> ToolFacts {
    ToolFacts {
        titles: ActionTitles {
            de: "Mail senden".to_owned(),
            en: "Send mail".to_owned(),
        },
        schema: json!({ "properties": { "code": { "type": "string", "x-haex-secret": true } } }),
    }
}

#[test]
fn the_question_names_the_step_and_its_target_first() {
    let asked = question(
        "de",
        &request(
            json!({ "toolInput": { "body": "Bis  gleich", "to": ["anna@example.org"], "name": "Anna" } }),
        ),
        &send_mail(),
    );
    assert_eq!(
        asked,
        "Ich brauche deine Freigabe: Mail senden, Anna, Bis gleich, anna@example.org. \
         Soll ich das machen?"
    );
    let english = question("fr", &request(json!({})), &send_mail());
    assert!(english.contains("Send mail"), "{english}");
}

#[test]
fn ids_secrets_switches_and_long_texts_leave_only_a_hint() {
    let more = lexicon::say("say.approval.more", "de", &[]);
    for input in [
        json!({ "messageId": Uuid::new_v4() }),
        json!({ "url": format!("/geheim/{}/x", Uuid::new_v4()) }),
        json!({ "url": format!("geheim{}", Uuid::new_v4().simple()) }),
        json!({ "code": "4711-geheim" }),
        json!({ "permanent": true }),
        json!({ "command": "curl -H --token abc123" }),
        json!({ "body": "Wort ".repeat(40) }),
        json!({ "a": "1", "b": "2", "c": "3", "d": "4" }),
    ] {
        let asked = question("de", &request(json!({ "toolInput": input })), &send_mail());
        assert!(asked.contains(&more), "{asked}");
        assert!(!asked.contains("geheim"), "{asked}");
        assert!(!asked.contains("abc123"), "{asked}");
        assert!(asked.chars().count() < 250, "{asked}");
    }
}

#[test]
fn a_destructive_step_says_that_it_is_final() {
    let risky = json!({ "riskClass": "risky" });
    assert!(question("de", &request(risky), &send_mail())
        .contains("lässt sich nicht rückgängig machen"));
    let command = json!({
        "riskClass": "risky", "toolSource": "cli", "toolName": "run_command",
        "toolInput": { "command": "rm", "args": ["-r", "alt"] }
    });
    let asked = question(
        "de",
        &request(command.clone()),
        &ToolFacts {
            schema: json!({}),
            ..ToolFacts::default()
        },
    );
    assert!(asked.contains("run_command, rm, -r, alt"), "{asked}");
    assert!(asked.contains("vielleicht nicht rückgängig"), "{asked}");
    // Without the schema nothing says which value is a secret.
    let gone = question("de", &request(command), &ToolFacts::default());
    assert!(!gone.contains("alt"), "{gone}");
}

#[test]
fn a_decision_that_names_ids_needs_the_window_and_reads_none() {
    let request = request(json!({
        "toolName": "brain_decide", "toolSource": "action",
        "toolInput": { "disagreementId": "0198a3c2", "decision": "hold_both" }
    }));
    assert!(request.wants_window());
    let asked = question("de", &request, &ToolFacts::default());
    assert!(asked.contains("antworte dort"), "{asked}");
    assert!(!asked.contains("0198a3c2"), "{asked}");
}

#[test]
fn a_write_to_the_agent_memory_needs_the_window() {
    for page in [Value::Null, json!({ "description": "", "body": "alt" })] {
        let request = request(json!({ "memoryPage": page }));
        assert!(request.needs_window);
        let asked = question("de", &request, &send_mail());
        assert!(asked.contains("antworte dort"), "{asked}");
    }
    assert!(!request(json!({})).needs_window);
}

#[test]
fn a_tool_of_an_extension_is_named_with_its_extension() {
    let asked = question(
        "en",
        &request(json!({
            "toolSource": "haextension",
            "toolOrigin": {
                "extensionId": "x", "extensionName": "haex-mail", "toolTitleDe": "Mail senden",
                "toolTitleEn": "Send a mail", "dev": false
            }
        })),
        &ToolFacts::default(),
    );
    assert!(asked.contains("haex-mail: Send a mail"), "{asked}");
}

#[test]
fn a_value_cannot_change_the_sentence() {
    let asked = question(
        "de",
        &request(json!({ "toolInput": { "name": "{action}" } })),
        &send_mail(),
    );
    assert!(asked.contains("Mail senden, {action}."), "{asked}");
}
