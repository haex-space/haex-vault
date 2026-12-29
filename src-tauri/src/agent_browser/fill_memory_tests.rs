//! Tests for the entry a remembered fill holds for (spec 065 FR-021).

use super::sites::{fill_remembered_for, remember_fill, Site};
use crate::mcp_server::grant_rows::{rights_of, rows_of, GrantRow};
use crate::mcp_server::grants::{BrowserRights, Rights};

fn shop() -> Site {
    Site::parse("https://shop.example").expect("a site")
}

fn browser(rows: Vec<GrantRow>) -> BrowserRights {
    rights_of(rows).browser.expect("on")
}

#[test]
fn a_remembered_fill_holds_for_its_entry_only() {
    let mut rights = BrowserRights::switched_on();
    assert!(remember_fill(&mut rights, &shop(), "first"));
    assert!(fill_remembered_for(&rights, &shop(), "first"));
    assert!(!fill_remembered_for(&rights, &shop(), "other"));

    assert!(remember_fill(&mut rights, &shop(), "other"), "a new entry");
    assert!(fill_remembered_for(&rights, &shop(), "other"));
}

#[test]
fn the_entry_is_stored_with_the_website() {
    let mut granted = BrowserRights::switched_on();
    remember_fill(&mut granted, &shop(), "first");
    let rights = Rights {
        browser: Some(granted),
        ..Rights::default()
    };
    let read = browser(rows_of(&rights));
    assert!(fill_remembered_for(&read, &shop(), "first"));
}

#[test]
fn a_fill_remembered_without_an_entry_asks_once() {
    let row = |key: &str, level: &str, tags: Option<&str>| GrantRow {
        group: "browser".to_owned(),
        key: key.to_owned(),
        level: level.to_owned(),
        tags: tags.map(str::to_owned),
    };
    let mut rights = browser(vec![
        row("", "on", None),
        row("https://shop.example", "operate", Some(r#"["fill"]"#)),
    ]);
    assert!(rights.sites[&shop()].fill_remembered);
    assert!(!fill_remembered_for(&rights, &shop(), "first"));
    assert!(remember_fill(&mut rights, &shop(), "first"));
    assert!(fill_remembered_for(&rights, &shop(), "first"));
}
