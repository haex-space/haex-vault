//! Collecting a downloaded stream: limits, idle time, progress and broken streams.

use super::*;

#[test]
fn an_answer_without_size_or_checksum_names_no_target() {
    let hash = "ab".repeat(32);
    let base = "https://market.example";
    let url = "https://files.example/a.xt";
    for answer in [
        wire(None, Some(&hash), "1.0.0", url),
        wire(Some(10), None, "1.0.0", url),
        wire(Some(10), Some("abc"), "1.0.0", url),
        wire(Some(10), Some(&"zz".repeat(32)), "1.0.0", url),
    ] {
        let error = target_of(base, "1.0.0", answer).unwrap_err();
        assert_eq!(reason(error), kinds::NO_HASH);
    }
}

#[test]
fn an_answer_for_another_version_or_a_huge_bundle_names_no_target() {
    let hash = "AB".repeat(32);
    let base = "https://market.example";
    let url = "https://files.example/a.xt";

    let other = target_of(base, "1.0.0", wire(Some(10), Some(&hash), "1.0.1", url));
    assert_eq!(reason(other.unwrap_err()), kinds::SOURCE_BAD_RESPONSE);

    let huge = wire(Some(ARCHIVE_BYTES + 1), Some(&hash), "1.0.0", url);
    assert_eq!(
        reason(target_of(base, "1.0.0", huge).unwrap_err()),
        kinds::TOO_LARGE
    );

    let target = target_of(base, "1.0.0", wire(Some(10), Some(&hash), "1.0.0", url)).unwrap();
    assert_eq!(target.hash, hash.to_ascii_lowercase());
    assert_eq!(target.size, 10);
}

#[tokio::test]
async fn collecting_stops_at_the_first_byte_over_the_limit_without_reading_on() {
    let pulled = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&pulled);
    let stream = futures::stream::iter(0..1000u32).map(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok::<_, std::io::Error>(vec![0u8; 10])
    });
    let limits = Limits {
        max: 55,
        size: 55,
        hash: "00".repeat(32),
    };

    let result = collect(
        stream,
        limits,
        Duration::from_secs(20),
        &CancellationToken::new(),
        &mut |_| {},
    )
    .await;

    assert_eq!(reason(result.unwrap_err()), kinds::TOO_LARGE);
    assert_eq!(
        pulled.load(Ordering::SeqCst),
        6,
        "the sixth chunk crosses 55"
    );
}

#[tokio::test(start_paused = true)]
async fn a_silent_server_ends_the_download_after_the_idle_time() {
    let stream = futures::stream::once(async { Ok::<_, std::io::Error>(vec![1u8]) })
        .chain(futures::stream::pending());

    let result = collect(
        stream,
        limits(10, &"00".repeat(32)),
        Duration::from_secs(20),
        &CancellationToken::new(),
        &mut |_| {},
    )
    .await;

    assert_eq!(reason(result.unwrap_err()), kinds::SOURCE_TIMEOUT);
}

#[tokio::test(start_paused = true)]
async fn a_slow_but_steady_server_has_no_total_limit() {
    let stream = futures::stream::unfold(0u32, |n| async move {
        if n == 30 {
            return None;
        }
        tokio::time::sleep(Duration::from_secs(15)).await;
        Some((Ok::<_, std::io::Error>(vec![n as u8]), n + 1))
    });
    let bytes: Vec<u8> = (0..30u8).collect();

    let result = collect(
        stream,
        limits(30, &sha256(&bytes)),
        Duration::from_secs(20),
        &CancellationToken::new(),
        &mut |_| {},
    )
    .await;

    assert_eq!(result.unwrap(), bytes);
}

#[tokio::test(start_paused = true)]
async fn cancelling_in_the_middle_returns_nothing() {
    let cancel = CancellationToken::new();
    let stream = futures::stream::once(async { Ok::<_, std::io::Error>(vec![1u8]) })
        .chain(futures::stream::pending());
    let canceller = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        canceller.cancel();
    });

    let result = collect(
        stream,
        limits(10, &"00".repeat(32)),
        Duration::from_secs(20),
        &cancel,
        &mut |_| {},
    )
    .await;

    assert_eq!(reason(result.unwrap_err()), kinds::DOWNLOAD_CANCELLED);
}

#[tokio::test(start_paused = true)]
async fn progress_is_reported_at_most_every_interval_and_ends_complete() {
    let stream = futures::stream::unfold(0u32, |n| async move {
        if n == 20 {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
        Some((Ok::<_, std::io::Error>(vec![n as u8; 4]), n + 1))
    });
    let bytes: Vec<u8> = (0..20u8).flat_map(|n| [n; 4]).collect();
    let mut reports: Vec<(Instant, DownloadProgress)> = Vec::new();

    collect(
        stream,
        limits(80, &sha256(&bytes)),
        Duration::from_secs(20),
        &CancellationToken::new(),
        &mut |progress| reports.push((Instant::now(), progress)),
    )
    .await
    .unwrap();

    assert!(reports.len() < 20, "not one report per chunk");
    assert!(reports
        .windows(2)
        .all(|pair| pair[0].1.loaded <= pair[1].1.loaded));
    let (last, rest) = reports.split_last().unwrap();
    assert_eq!(
        last.1,
        DownloadProgress {
            loaded: 80,
            total: 80
        }
    );
    for pair in rest.windows(2) {
        assert!(pair[1].0 - pair[0].0 >= PROGRESS_INTERVAL);
    }
}

#[tokio::test]
async fn a_stream_that_breaks_is_unreachable() {
    let stream = futures::stream::iter(vec![Ok(vec![1u8, 2]), Err(std::io::Error::other("reset"))]);

    let result = collect(
        stream,
        limits(10, &"00".repeat(32)),
        Duration::from_secs(20),
        &CancellationToken::new(),
        &mut |_| {},
    )
    .await;

    assert_eq!(reason(result.unwrap_err()), kinds::SOURCE_UNREACHABLE);
}

#[tokio::test]
async fn an_empty_body_is_a_size_mismatch_not_a_valid_bundle() {
    let result = collect(
        chunks(Vec::new()),
        limits(5, &sha256(b"")),
        Duration::from_secs(20),
        &CancellationToken::new(),
        &mut |_| {},
    )
    .await;

    assert_eq!(reason(result.unwrap_err()), kinds::SIZE_MISMATCH);
}
