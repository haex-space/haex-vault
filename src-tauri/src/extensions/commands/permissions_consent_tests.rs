//! The permission questions of extensions in the consent register (spec 126 T020).

use super::*;
use crate::consent::{self, Decided, Missing, OpenQuestion};
use crate::storage::query::Query as _;

fn asked(s: &Setup) -> (String, Option<OpenQuestion>) {
    let request = s
        .recorded
        .named("extension-permission-request")
        .pop()
        .unwrap();
    let id = request["requestId"].as_str().unwrap().to_owned();
    let open = consent::register()
        .questions()
        .into_iter()
        .find(|open| open.id == id);
    (id, open)
}

/// A table of a second, installed extension: for a missing one no yes is offered.
fn installed_foreign(s: &Setup) -> String {
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/extension_bundles/good-tools.xt"),
    )
    .unwrap();
    let id = install(&s.ctx.db, &bytes, vec![], false, s.ctx.device, 2)
        .unwrap()
        .ids
        .extension_id;
    let (public_key, name) = s
        .ctx
        .db
        .read_blocking(move |q| {
            q.query_row(
                "SELECT public_key, name FROM extensions WHERE id = ?1",
                &[&id.to_string()],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
        })
        .unwrap()
        .unwrap();
    format!("{public_key}__{name}__events")
}

fn read_of(s: &Setup, table: &str) -> u16 {
    let params = serde_json::json!({ "sql": format!("SELECT * FROM \"{table}\"") });
    match call(&s.ctx, "extension_database_query", &params) {
        Ok(_) => 0,
        Err(e) => e.code.as_u16(),
    }
}

#[test]
fn a_yes_of_the_register_lets_the_next_call_pass_and_closes_the_dialog() {
    let s = setup();
    let table = installed_foreign(&s);
    assert_eq!(read_of(&s, &table), 1004);
    let (id, open) = asked(&s);
    assert!(open.is_some(), "the question is in the register");

    assert_eq!(consent::register().decide(&id, true), Decided::Taken);

    let gone = s.recorded.named("extension-permission-request-cancelled");
    assert_eq!(gone.last().unwrap()["requestId"], id);
    let started = std::time::Instant::now();
    let told = || {
        s.recorded
            .named("extension-frame-event")
            .iter()
            .any(|event| event["type"] == "extension:permission-resolved")
    };
    while !told() && started.elapsed() < std::time::Duration::from_secs(30) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(told(), "the frame hears of the decision");
    assert_eq!(read_of(&s, &table), 2000, "granted: SQLite answers");
    assert_eq!(consent::register().decide(&id, true), Decided::TooLate);
}

#[test]
fn for_a_missing_target_the_register_offers_no_yes() {
    let s = setup();
    assert_eq!(read_foreign(&s), 1004);
    let (id, _) = asked(&s);
    assert_eq!(
        consent::register().decide(&id, true),
        Decided::Needs(Missing::YesNotOffered)
    );
    assert_eq!(consent::register().decide(&id, false), Decided::Taken);
}

#[test]
fn an_answer_in_the_window_closes_the_question() {
    let s = setup();
    assert_eq!(read_foreign(&s), 1004);
    let (id, _) = asked(&s);

    resolve_open(&s, PermissionDecision::Deny, false);

    assert!(asked(&s).1.is_none());
    assert_eq!(consent::register().decide(&id, true), Decided::TooLate);
}

#[test]
fn closing_the_vault_takes_the_questions_along() {
    let s = setup();
    assert_eq!(read_foreign(&s), 1004);
    let (id, open) = asked(&s);
    assert!(open.is_some());

    s.ctx.host.permissions.close();

    assert_eq!(consent::register().decide(&id, false), Decided::TooLate);
}
