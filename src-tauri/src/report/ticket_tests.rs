//! Tests of the ticket draft (spec 117 T036, research R10, R11, FR-010a, SC-005).

use url::Url;

use super::*;
use crate::message_history::types::{MessageHistoryKind, MessageHistorySource};

const AT: i64 = 1_795_000_000_000;

fn values() -> ScrubValues {
    ScrubValues {
        homes: vec!["/home/anna".to_owned()],
        user: Some("anna".to_owned()),
        hosts: vec!["anna-laptop".to_owned()],
    }
}

fn environment() -> Environment {
    Environment {
        app_version: "3.2.1".to_owned(),
        build: "release",
        arch: "x86_64",
        os: "Linux 7.3 (CachyOS)".to_owned(),
        log_level: "standard".to_owned(),
    }
}

fn entry(source: MessageHistorySource, key: &str, at: i64, title: &str) -> MessageHistoryEntry {
    MessageHistoryEntry {
        source,
        key: key.to_owned(),
        at,
        first_at: None,
        kind: MessageHistoryKind::Error,
        level: (source != MessageHistorySource::Toast).then(|| "ERROR".to_owned()),
        origin: "Passwörter".to_owned(),
        title: title.to_owned(),
        text: None,
        repeats: None,
    }
}

fn error_toast() -> MessageHistoryEntry {
    let mut toast = entry(
        MessageHistorySource::Toast,
        "t1",
        AT,
        "Import of /home/anna/vault.db failed on anna-laptop",
    );
    toast.text = Some("peer 192.168.1.20 refused anna".to_owned());
    toast
}

fn cause() -> MessageHistoryEntry {
    let mut line = entry(
        MessageHistorySource::Log,
        "l1",
        AT - 800,
        "legacy_haex_vault: a title is a blob",
    );
    line.kind = MessageHistoryKind::Warning;
    line.level = Some("WARN".to_owned());
    line.text = Some("at row 3 of /home/anna/old.db".to_owned());
    line
}

/// The decoded `title`, `body` and `labels` of a link.
fn params(link: &str) -> (String, String, String) {
    let url = Url::parse(link).unwrap();
    assert_eq!(url.as_str().split('?').next(), Some(NEW_ISSUE));
    let get = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
            .unwrap_or_default()
    };
    (get("title"), get("body"), get("labels"))
}

fn assert_no_personal(text: &str) {
    for personal in ["anna", "/home", "192.168"] {
        assert!(!text.contains(personal), "{personal} left in:\n{text}");
    }
}

#[test]
fn the_draft_holds_title_environment_entry_and_neighbours_all_scrubbed() {
    let toast = error_toast();
    let ticket = draft(&toast, &[cause(), toast.clone()], &environment(), &values());

    assert_eq!(
        ticket.title,
        "[error] Import of ~/vault.db failed on <host>"
    );
    for line in [
        "App: 3.2.1 (release)",
        "Architecture: x86_64",
        "Operating system: Linux 7.3 (CachyOS)",
        "Diagnostic log: standard",
    ] {
        assert!(ticket.environment.contains(line), "{line}");
        assert!(ticket.body.contains(line), "{line}");
    }
    assert!(ticket.body.contains("peer <address> refused <user>"));
    assert!(ticket.body.contains("legacy_haex_vault: a title is a blob"));
    assert!(ticket.body.contains("at row 3 of ~/old.db"));
    assert!(
        ticket.body.contains("```text"),
        "the entry stands in a fenced block"
    );
    for field in [
        &ticket.title,
        &ticket.environment,
        &ticket.body,
        &ticket.link_body,
    ] {
        assert_no_personal(field);
    }

    assert!(!ticket.shortened);
    assert_eq!(ticket.link_body, ticket.body);
    let (title, body, labels) = params(&ticket.link);
    assert_eq!(
        (title.as_str(), body.as_str()),
        (ticket.title.as_str(), ticket.link_body.as_str())
    );
    assert_eq!(labels, "bug");
    assert_eq!(ticket.security_link, SECURITY_REPORT);
}

#[test]
fn the_entry_itself_is_marked_among_its_neighbours() {
    let toast = error_toast();
    let ticket = draft(&toast, &[cause(), toast.clone()], &environment(), &values());
    let marked: Vec<_> = ticket
        .body
        .lines()
        .filter(|line| line.starts_with(CURRENT))
        .collect();
    assert_eq!(marked.len(), 1, "{}", ticket.body);
    assert!(marked[0].contains("Import of ~/vault.db"));
}

#[test]
fn the_title_takes_the_first_80_characters_of_the_entry() {
    let long = entry(MessageHistorySource::Log, "l", AT, &"x".repeat(200));
    let ticket = draft(&long, &[], &environment(), &values());
    assert_eq!(ticket.title, format!("[error] {}", "x".repeat(80)));
}

#[test]
fn the_environment_names_no_device_and_no_vault() {
    let environment = Environment::of_device("verbose");
    let text = environment.text();
    assert_eq!(text.lines().count(), 4, "{text}");
    assert!(text.contains("Diagnostic log: verbose"));
    for host in ScrubValues::from_device().hosts {
        assert!(!text.contains(&host), "{host}");
    }
}

/// The link stays within the bound and carries the environment and the cut entry; the full draft
/// stays in `body`.
fn assert_shortened(
    entry: &MessageHistoryEntry,
    neighbours: &[MessageHistoryEntry],
) -> MessageHistoryTicket {
    let ticket = draft(entry, neighbours, &environment(), &values());
    assert!(ticket.shortened);
    assert!(
        ticket.link.len() <= MAX_LINK,
        "{} characters",
        ticket.link.len()
    );
    let (title, body, _) = params(&ticket.link);
    assert_eq!(
        (title.as_str(), body.as_str()),
        (ticket.title.as_str(), ticket.link_body.as_str())
    );
    assert!(ticket.link_body.contains("Diagnostic log: standard"));
    assert!(!ticket.link_body.contains(AROUND_HEADING));
    assert!(ticket.body.contains(AROUND_HEADING));
    ticket
}

#[test]
fn a_long_entry_is_cut_in_the_link_and_kept_whole_in_the_body() {
    let mut long = error_toast();
    let text = "the stack of the failure ".repeat(330);
    assert!(text.len() > 8 * 1024);
    long.text = Some(text.clone());
    let ticket = assert_shortened(&long, &[cause(), long.clone()]);
    assert!(ticket.link_body.contains(CUT_MARK));
    assert!(ticket.body.contains(text.trim_end()));
    assert!(!ticket.body.contains(CUT_MARK));
}

#[test]
fn text_that_encodes_to_many_bytes_is_cut_by_its_encoded_length() {
    let mut wide = error_toast();
    wide.text = Some("Überweisung € 😀 ".repeat(400));
    let ticket = assert_shortened(&wide, &[wide.clone()]);
    assert!(ticket.link_body.contains(CUT_MARK));
}

#[test]
fn many_neighbours_leave_the_link_with_the_whole_entry() {
    let toast = error_toast();
    let mut neighbours: Vec<_> = (0..100)
        .map(|i| {
            let mut line = cause();
            line.key = format!("l{i}");
            line.at = AT - 5_000 + i * 50;
            line.text = Some("a long line of what happened around it ".repeat(3));
            line
        })
        .collect();
    neighbours.push(toast.clone());
    let ticket = assert_shortened(&toast, &neighbours);
    assert!(!ticket.link_body.contains(CUT_MARK), "the entry fits whole");
    assert!(ticket.link_body.contains("peer <address> refused <user>"));
}

#[test]
fn a_fence_is_longer_than_any_backticks_in_the_text() {
    let mut toast = error_toast();
    toast.text = Some("before\n````\ninside\n````\nafter".to_owned());
    let ticket = draft(&toast, &[], &environment(), &values());
    assert!(ticket.body.contains("`````text"), "{}", ticket.body);
}
