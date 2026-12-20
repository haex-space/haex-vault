use super::*;

#[tokio::test]
async fn each_suite_call_uses_the_same_run_budget() {
    let first = FakeBackend {
        rows: (1..=300).map(raw).collect(),
        ..FakeBackend::default()
    };
    let second = FakeBackend {
        rows: (301..=600).map(raw).collect(),
        ..FakeBackend::default()
    };
    let mut budget = HarvestBudget::default();
    let first_delivery = run_suite(
        &first,
        &extension(),
        &suites(),
        "files",
        "run-1",
        Duration::from_millis(5000),
        1,
        &mut budget,
    )
    .await;
    let second_delivery = run_suite(
        &second,
        &extension(),
        &suites(),
        "files",
        "run-1",
        Duration::from_millis(5000),
        1 + i64::try_from(first_delivery.rows.len()).unwrap(),
        &mut budget,
    )
    .await;

    assert_eq!(
        first_delivery.rows.len() + second_delivery.rows.len(),
        MAX_ROWS
    );
    assert_eq!(
        reasons(&second_delivery),
        [("more than 500 rows".to_owned(), 100)]
    );
}

#[test]
fn text_budget_is_shared_across_suite_harvests_of_one_run() {
    let heavy = |seq| RawRow {
        detail: Some("x".repeat(8 * 1024)),
        ..raw(seq)
    };
    let mut budget = HarvestBudget::default();
    let first = harvest(
        &extension(),
        &suites(),
        RawRows {
            rows: (1..=20).map(heavy).collect(),
            omitted: 0,
        },
        1,
        &mut budget,
    );
    let second = harvest(
        &extension(),
        &suites(),
        RawRows {
            rows: (21..=40).map(heavy).collect(),
            omitted: 0,
        },
        1 + i64::try_from(first.rows.len()).unwrap(),
        &mut budget,
    );

    assert!(first.rows.len() + second.rows.len() <= MAX_ROWS);
    assert!(
        first
            .rows
            .iter()
            .chain(&second.rows)
            .map(|row| row.detail.as_ref().map_or(0, String::len))
            .sum::<usize>()
            <= MAX_BYTES
    );
    assert_eq!(reasons(&second), [("more than 256 KiB".to_owned(), 9)]);
}
