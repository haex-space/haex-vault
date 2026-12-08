//! The log level switch, its announcements, the 24 hour verbose timer setting and cutting the archives down.

use super::*;

#[tokio::test]
async fn a_fresh_vault_starts_at_standard_writable_and_announces_its_session() {
    let f = Fixture::new().await;
    f.start().await;

    let status = status();
    assert_eq!(status.level, LogLevel::Standard);
    assert_eq!(status.until_ms, None);
    assert!(status.writable);
    assert!(status.session_id.is_some());
    assert_eq!(log::max_level(), LevelFilter::Info);
    assert!(f.folder().join("haex.log").exists());
    let events = f.events();
    assert_eq!(events.len(), 1, "one event at the start");
    assert_eq!(
        events[0], status,
        "the event carries the token of this unlock"
    );
}

#[tokio::test]
async fn nothing_is_attached_before_the_start_and_after_the_end() {
    let f = Fixture::new().await;
    assert_eq!(status().session_id, None);
    ui_message("any", UiLevel::Error, "nowhere");
    assert!(!f.folder().exists());

    f.start().await;
    end();
    assert_eq!(status().session_id, None);
    assert_eq!(status().level, LogLevel::Standard);
    assert_eq!(log::max_level(), LevelFilter::Info);
    assert!(!expiry_running());
}

#[tokio::test]
async fn verbose_sets_debug_and_ends_24_hours_after_the_switch() {
    let f = Fixture::new().await;
    f.start().await;
    let before = now_ms();

    let status = f.switch(LogLevel::Verbose).await;

    assert_eq!(status.level, LogLevel::Verbose);
    let until = status.until_ms.expect("an end time");
    assert!(until >= before + DAY_MS && until <= now_ms() + DAY_MS);
    assert_eq!(log::max_level(), LevelFilter::Debug);
    assert_eq!(f.stored().state.level, LogLevel::Verbose);
    assert!(expiry_running(), "the timer runs without a restart");
}

#[tokio::test]
async fn repeating_the_level_in_force_changes_nothing() {
    let f = Fixture::new().await;
    f.start().await;
    f.switch(LogLevel::Verbose).await;
    let events = f.events().len();
    let until = status().until_ms;

    f.switch(LogLevel::Verbose).await;

    assert_eq!(f.events().len(), events, "no second event");
    assert_eq!(status().until_ms, until, "the end is not pushed out");
}

#[tokio::test]
async fn each_change_is_announced_once_with_the_token_of_the_unlock() {
    let f = Fixture::new().await;
    f.start().await;
    let session = status().session_id;

    f.switch(LogLevel::Verbose).await;
    f.switch(LogLevel::Standard).await;

    let events = f.events();
    assert_eq!(events.len(), 3, "the start and two changes");
    assert_eq!(events[1].level, LogLevel::Verbose);
    assert_eq!(events[2].level, LogLevel::Standard);
    assert!(events.iter().all(|event| event.session_id == session));
}

#[tokio::test]
async fn standard_cancels_the_timer_and_restores_info() {
    let f = Fixture::new().await;
    f.start().await;
    f.switch(LogLevel::Verbose).await;
    assert!(expiry_running());

    let status = f.switch(LogLevel::Standard).await;

    assert_eq!(status.level, LogLevel::Standard);
    assert_eq!(status.until_ms, None);
    assert_eq!(log::max_level(), LevelFilter::Info);
    assert!(!expiry_running());
    assert_eq!(DEADLINE.left(std::time::Instant::now()), None);
    assert_eq!(f.stored().state, expiry::LevelState::STANDARD);
}

#[tokio::test]
async fn switching_back_to_standard_cuts_the_archives_down_at_once() {
    let f = Fixture::new().await;
    f.start().await;
    f.switch(LogLevel::Verbose).await;
    let record = "v".repeat(16 * 1024 - 100);
    for number in 0..200 {
        SINK.write_record(
            Level::Debug,
            "haex_lib::test",
            &format!("{number:03} {record}"),
        );
    }

    f.switch(LogLevel::Standard).await;

    let limits = LogLevel::Standard.limits();
    let mut total = 0u64;
    let mut files = 0usize;
    for entry in std::fs::read_dir(f.folder()).unwrap() {
        let entry = entry.unwrap();
        let len = entry.metadata().unwrap().len();
        assert!(
            len <= limits.bytes,
            "{:?} is {len} bytes",
            entry.file_name()
        );
        total += len;
        files += 1;
    }
    assert!(files <= limits.files, "{files} files");
    assert!(total <= limits.bytes * limits.files as u64);
    SINK.flush_sync();
    let newest = std::fs::read_to_string(f.folder().join("haex.log")).unwrap();
    assert!(newest.contains("] 199 "), "the newest record stays");
    assert!(
        newest.lines().all(|line| line.starts_with('[')),
        "no record is split"
    );
}
