//! The measurement of a full history (spec 117 T042, SC-004, research R5): how long a page takes
//! with 500 kept toasts and the largest log of spec 098.

use std::time::{Duration, Instant};

use super::*;
use crate::diagnostic_log::rotation::Limits;

/// Fills every log file of the "Ausführlich" limits, the archives older than the current file.
/// Returns the number of records.
fn fill_log(f: &Fixture) -> i64 {
    let Limits { files, bytes } = Limits::VERBOSE;
    let bytes = usize::try_from(bytes).unwrap();
    let mut records = 0;
    for index in (0..files).rev() {
        let mut text = String::with_capacity(bytes);
        while text.len() < bytes {
            // Four records a second, ending before the base moment.
            let at = f.base - jiff::SignedDuration::from_millis(250 * (200_000 - records));
            let message = format!("read page {records} of the account, 200 messages, 14 ms");
            text.push_str(&format_record(
                at,
                Level::Info,
                "haex_vault::mail",
                &message,
            ));
            text.push('\n');
            records += 1;
        }
        let name = match index {
            0 => FILE_NAME.to_owned(),
            index => format!("{FILE_NAME}.{index}"),
        };
        std::fs::write(f.logs.path().join(name), text).unwrap();
    }
    records
}

async fn fill_toasts(f: &Fixture) {
    let (device, base) = (f.device, f.at(0));
    f.db.write(move |tx| {
        for n in 0..store::MAX_ROWS {
            let at = base - n * 1_000;
            let toast = MessageHistoryToast {
                id: format!("toast-{n}"),
                kind: MessageHistoryKind::Error,
                title: format!("Import {n} fehlgeschlagen"),
                description: Some("Die Datei ließ sich nicht lesen.".to_owned()),
                origin: "Passwörter".to_owned(),
                first_at: at,
                last_at: at,
                repeats: 1,
            };
            store::upsert(tx, device, &toast)?;
        }
        Ok(())
    })
    .await
    .unwrap();
}

/// Run with `--ignored --nocapture`. The bound is SC-004 on this machine; a phone is slower, so
/// the printed times count, not the pass alone.
#[tokio::test]
#[ignore = "measurement"]
async fn a_page_of_a_full_history_takes_under_a_second() {
    let f = Fixture::new();
    fill_toasts(&f).await;
    let records = fill_log(&f);
    let errors = MessageHistoryQuery {
        kinds: vec![MessageHistoryKind::Error],
        ..query(MAX_LIMIT)
    };
    let text = |text: &str| MessageHistoryQuery {
        text: Some(text.to_owned()),
        ..query(MAX_LIMIT)
    };
    let cases = [
        ("no filter", query(MAX_LIMIT), 200),
        ("errors only", errors, 200),
        ("text of the oldest record", text("read page 0 of"), 1),
        ("text without a match", text("no such words"), 0),
    ];
    println!("{records} log records, {} toasts", store::MAX_ROWS);
    let mut slowest = Duration::ZERO;
    for (name, query, expected) in cases {
        let mut times = Vec::new();
        for _ in 0..5 {
            let started = Instant::now();
            let page = f.page(query.clone()).await;
            times.push(started.elapsed());
            assert!(page.log_readable, "{name}");
            assert_eq!(page.entries.len(), expected, "{name}");
        }
        times.sort_unstable();
        println!("{name}: median {:?}, slowest {:?}", times[2], times[4]);
        slowest = slowest.max(times[4]);
    }
    assert!(slowest < Duration::from_secs(1), "slowest page {slowest:?}");
}
