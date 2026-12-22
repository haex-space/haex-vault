use super::*;

#[tokio::test]
async fn timeout_progress_uses_the_last_buffered_row_even_when_harvesting_drops_it() {
    let backend = FakeBackend {
        rows: (1..=501).map(raw).collect(),
        call: Some(CallFailure {
            kind: FailureKind::TimedOut,
            message: "the extension did not answer in time".to_owned(),
        }),
        ..FakeBackend::default()
    };
    let delivered = run(&backend).await;
    let seen = delivered.rows.last().unwrap().detail.as_deref().unwrap();
    assert!(seen.contains("files.check-501"), "{seen}");
}

#[tokio::test]
async fn timeout_progress_is_unknown_when_rows_were_omitted() {
    let backend = FakeBackend {
        rows: vec![raw(1)],
        omitted: 2,
        call: Some(CallFailure {
            kind: FailureKind::TimedOut,
            message: "the extension did not answer in time".to_owned(),
        }),
        ..FakeBackend::default()
    };
    let delivered = run(&backend).await;
    let seen = delivered.rows.last().unwrap().detail.as_deref().unwrap();
    assert!(seen.contains("unknown point"), "{seen}");
}

#[tokio::test]
async fn timeout_progress_uses_invalid_buffered_rows() {
    let mut invalid = raw(1);
    invalid.outcome = Some("unknown".to_owned());
    let backend = FakeBackend {
        rows: vec![invalid],
        call: Some(CallFailure {
            kind: FailureKind::TimedOut,
            message: "the extension did not answer in time".to_owned(),
        }),
        ..FakeBackend::default()
    };
    let delivered = run(&backend).await;
    let seen = delivered.rows.last().unwrap().detail.as_deref().unwrap();
    assert!(seen.contains("files.check-1"), "{seen}");
}
