//! Tests of the `media` suite (spec 111 T026): the media server on this device's loopback, asked
//! with ranges, tokens and scopes.

use super::media::{expect_range, expect_status, suite, Answer};
use crate::selftest::suite::{validate, Outcome, Progress};

async fn run(id: &str) -> Outcome {
    let suite = suite();
    let check = suite
        .checks
        .iter()
        .find(|check| check.id == id)
        .unwrap_or_else(|| panic!("no check {id}"));
    (check.run)(Progress::default()).await
}

#[tokio::test]
async fn every_check_of_the_suite_passes_against_the_real_server() {
    let suite = suite();
    validate(std::slice::from_ref(&suite)).expect("a usable suite");
    assert!(suite.checks.len() >= 6, "{}", suite.checks.len());
    for check in &suite.checks {
        let outcome = (check.run)(Progress::default()).await;
        assert_eq!(outcome, Outcome::Passed, "{}", check.id);
    }
}

#[tokio::test]
async fn a_known_check_is_reachable_by_its_id() {
    assert_eq!(run("media.range").await, Outcome::Passed);
}

fn answer(status: u16, head: &str, body: &[u8]) -> Answer {
    Answer {
        status,
        head: head.to_owned(),
        body: body.to_vec(),
    }
}

#[test]
fn a_wrong_status_is_reported_with_what_was_asked_and_seen() {
    let whole_instead_of_part = answer(200, "HTTP/1.1 200 OK\r\n\r\n", b"abc");
    let error = expect_status(&whole_instead_of_part, 206).expect_err("a 200 is not a 206");
    assert!(error.contains("200") && error.contains("206"), "{error}");
    assert!(expect_status(&answer(206, "HTTP/1.1 206 Partial Content\r\n", b""), 206).is_ok());
}

#[test]
fn a_range_answer_with_the_wrong_bytes_or_header_is_refused() {
    let content: Vec<u8> = (0..20).collect();
    let good = answer(
        206,
        "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 2-5/20\r\n\r\n",
        &content[2..6],
    );
    assert!(expect_range(&good, &content, 2, 5).is_ok());

    let wrong_bytes = answer(
        206,
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 2-5/20\r\n\r\n",
        &content[3..7],
    );
    assert!(expect_range(&wrong_bytes, &content, 2, 5).is_err());

    let wrong_header = answer(
        206,
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 2-6/20\r\n\r\n",
        &content[2..6],
    );
    assert!(expect_range(&wrong_header, &content, 2, 5).is_err());

    let no_header = answer(206, "HTTP/1.1 206 Partial Content\r\n\r\n", &content[2..6]);
    assert!(expect_range(&no_header, &content, 2, 5).is_err());
}
