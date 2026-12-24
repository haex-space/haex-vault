//! Tests for the knowledge-base operation results.

use super::recheck_result;
use serde_json::json;

#[test]
fn a_completed_quote_check_keeps_its_verdict_when_origin_is_unavailable() {
    assert_eq!(
        recheck_result(None, &["quote_missing"]),
        json!({
            "rechecked": true,
            "outcomes": ["quote_missing"],
            "origin": null,
        })
    );
}

#[test]
fn a_completed_quote_check_adds_its_verdict_to_the_origin() {
    assert_eq!(
        recheck_result(Some(json!({ "id": "quote" })), &["verified"]),
        json!({ "id": "quote", "rechecked": true, "outcomes": ["verified"] })
    );
}
