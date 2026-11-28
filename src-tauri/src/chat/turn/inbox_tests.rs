//! Spec 072 T155: the inbox of a running turn.

use std::sync::Arc;

use uuid::Uuid;

use super::{Entry, Inbox, Push, ReadAttachments};

fn entry(text: &str) -> Entry {
    Entry {
        key: Uuid::new_v4(),
        text: text.to_owned(),
        attachments: Vec::new(),
        reader: Arc::new(|_| ReadAttachments::default()),
    }
}

#[test]
fn entries_come_out_in_the_order_they_went_in() {
    let mut inbox = Inbox::default();
    for text in ["one", "two", "three"] {
        assert_eq!(inbox.push(entry(text)), Push::Held);
    }

    let texts: Vec<_> = inbox.take_all().into_iter().map(|e| e.text).collect();

    assert_eq!(texts, ["one", "two", "three"]);
    assert!(inbox.is_empty());
    assert!(
        inbox.is_open(),
        "taking leaves the inbox open for the next round"
    );
}

#[test]
fn a_closed_inbox_refuses_and_holds_nothing() {
    let mut inbox = Inbox::default();
    assert_eq!(inbox.push(entry("kept?")), Push::Held);

    inbox.close();

    assert!(!inbox.is_open());
    assert!(inbox.take_all().is_empty(), "what it held was not taken");
    assert_eq!(inbox.push(entry("late")), Push::Closed);
    assert!(inbox.is_empty());
}

#[test]
fn an_entry_withdrawn_before_it_is_taken_is_gone_and_after_it_is_not() {
    let mut inbox = Inbox::default();
    let (first, second) = (entry("one"), entry("two"));
    let (first_key, second_key) = (first.key, second.key);
    inbox.push(first);
    inbox.push(second);

    assert!(inbox.withdraw(first_key));
    let taken = inbox.take_all();
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].key, second_key);

    assert!(!inbox.withdraw(second_key), "the turn took it already");
    assert!(!inbox.withdraw(Uuid::new_v4()), "never held");
}

#[test]
fn a_retry_with_the_key_of_a_held_entry_is_held_once() {
    let mut inbox = Inbox::default();
    let first = entry("same message");
    let again = Entry {
        text: "same message".to_owned(),
        ..first.clone()
    };

    assert_eq!(inbox.push(first), Push::Held);
    assert_eq!(inbox.push(again), Push::Held);

    assert_eq!(inbox.len(), 1);
}
