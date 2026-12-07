//! How a cancel or a model error ends a request.

use super::*;

#[tokio::test]
async fn a_cancel_ends_a_stream_that_never_opens() {
    let cancel = CancellationToken::new();
    cancel.cancel();
    let result = run_everyday(
        &Stalled,
        "m",
        true,
        &one_request("Wie spät ist es?"),
        &embedded_tools(),
        &embedded_mail_tools(),
        &embedded_world(),
        Profile::Desktop,
        None,
        &cancel,
    )
    .await;
    assert!(matches!(
        result,
        Err(crate::chat::eval::runner::EvalError::Cancelled)
    ));
}

#[tokio::test]
async fn a_model_error_ends_only_its_request() {
    let set = load_set(
        &json!({
            "version": 1,
            "mailTools": MAIL_TOOLS_SOURCE,
            "requests": [
                { "id": "a", "lang": "de", "category": "no_tool", "phrasing": "clean", "text": "x", "expect": "refusal" },
                { "id": "b", "lang": "de", "category": "no_tool", "phrasing": "clean", "text": "y", "expect": "refusal" }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let runs = run_everyday(
        &Failing,
        "m",
        true,
        &set,
        &embedded_tools(),
        &embedded_mail_tools(),
        &embedded_world(),
        Profile::Desktop,
        None,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|r| r.trace.end == End::Error));
    assert!(runs[0].trace.text.contains("does not fit the context"));
}
