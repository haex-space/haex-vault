//! Spec 072 FR-100, T157: a message injected into the running turn meets the fitting of spec 086.

use super::fit::{estimated, fit, size_in_chars};
use super::fit_tests::{call, content_of, page_result, reads, request, result, user};
use super::ghost::GHOST_START;

#[test]
fn the_results_before_an_injected_message_still_count_as_the_latest_round() {
    let page = "p".repeat(20_000);
    let mut request = request(vec![
        user("Öffne a"),
        call("1"),
        result("1", &page),
        user("und danach b"),
    ]);

    assert!(fit(&mut request, 4096, &estimated, &reads()));

    let content = content_of(&request, 2);
    assert!(
        !content.starts_with("[An earlier tool result was left out"),
        "the result the model has not seen is cut, not left out: {content}"
    );
    assert!(content.contains("did not fit the context"), "{content}");
    assert_eq!(request.messages[3].content, "und danach b");
}

#[test]
fn several_injected_messages_after_a_round_leave_that_round_the_latest() {
    let page = "p".repeat(20_000);
    let mut request = request(vec![
        user("Öffne a"),
        call("1"),
        result("1", &page),
        user("und danach b"),
        user("und c"),
    ]);

    assert!(fit(&mut request, 4096, &estimated, &reads()));

    assert!(content_of(&request, 2).contains("did not fit the context"));
}

#[test]
fn an_older_result_is_still_left_out_and_the_injected_text_is_never_touched() {
    // 4096 tokens: the budget is 3072 tokens = 9216 characters; the first page alone is over it.
    let big = "x".repeat(12_000);
    let mut request = request(vec![
        user("Öffne a"),
        call("1"),
        result("1", &big),
        call("2"),
        result("2", "kurz"),
        user("und danach b"),
    ]);

    assert!(fit(&mut request, 4096, &estimated, &reads()));

    // The results of the second call are the round the model has not seen; the first is older.
    assert!(content_of(&request, 2).starts_with(GHOST_START));
    assert_eq!(content_of(&request, 4), "kurz");
    assert_eq!(request.messages[5].content, "und danach b");
}

#[test]
fn a_small_context_is_never_overfilled_by_an_injection_after_a_large_result() {
    let page = page_result(40_000, 400);
    let mut request = request(vec![
        user("Öffne a"),
        call("1"),
        result("1", &page),
        user("lies auch die zweite Seite"),
    ]);

    fit(&mut request, 8192, &estimated, &reads());

    assert!(
        size_in_chars(&request) <= 3 * (8192 - 1024) + 200,
        "{}",
        size_in_chars(&request)
    );
    serde_json::from_str::<serde_json::Value>(content_of(&request, 2)).expect("still a page");
}

// Spec 086 FR-012a meets spec 072 FR-100: the ghost header of an earlier result names its call, while
// the results right before an injected message are the latest round and are cut, never ghosted.
#[test]
fn an_earlier_result_gets_its_ghost_and_the_latest_round_before_an_injection_is_only_cut() {
    let old = "o".repeat(6_000);
    let big = "n".repeat(20_000);
    let mut request = request(vec![
        user("Öffne a"),
        call("1"),
        result("1", &old),
        call("2"),
        result("2", &big),
        user("und danach b"),
    ]);

    assert!(fit(&mut request, 4096, &estimated, &reads()));

    let ghost = content_of(&request, 2);
    assert!(ghost.starts_with(GHOST_START), "{ghost}");
    assert!(
        ghost.contains("browser_open("),
        "the header names the call: {ghost}"
    );
    assert!(ghost.contains("6000 characters"), "{ghost}");
    let latest = content_of(&request, 4);
    assert!(
        !latest.starts_with(GHOST_START),
        "the round before the injection is cut, not left out: {latest}"
    );
    assert!(latest.contains("did not fit the context"), "{latest}");
    assert_eq!(request.messages[5].content, "und danach b");
}
