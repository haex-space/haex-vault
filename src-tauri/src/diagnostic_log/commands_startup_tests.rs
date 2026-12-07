//! How a stored level is treated at the start and when the log cannot start.

use super::*;

#[tokio::test]
async fn a_verbose_of_an_earlier_run_is_reset_at_the_start() {
    let f = Fixture::new().await;
    f.store_raw("verbose", Some(now_ms() + DAY_MS), Some("another-run"));

    f.start().await;

    assert_eq!(status().level, LogLevel::Standard);
    assert_eq!(log::max_level(), LevelFilter::Info);
    assert!(!f.stored().rewrite, "the row was rewritten as Standard");
    assert_eq!(f.stored().state, expiry::LevelState::STANDARD);
    assert!(!expiry_running());
    assert_eq!(f.events().last().unwrap().level, LogLevel::Standard);
}

#[tokio::test]
async fn a_verbose_of_this_run_that_has_not_ended_stays_and_keeps_its_timer() {
    let f = Fixture::new().await;
    f.start().await;
    f.switch(LogLevel::Verbose).await;
    let until = status().until_ms;

    // The same run opens the vault again (a second vault session).
    f.start().await;

    assert_eq!(status().level, LogLevel::Verbose);
    assert_eq!(status().until_ms, until);
    assert!(expiry_running());
}

#[tokio::test]
async fn a_damaged_row_starts_at_standard_and_is_rewritten() {
    let f = Fixture::new().await;
    f.store_raw("loud", None, None);

    f.start().await;

    assert_eq!(status().level, LogLevel::Standard);
    assert_eq!(f.stored().state, expiry::LevelState::STANDARD);
    assert!(!f.stored().rewrite);
}

#[tokio::test]
async fn a_log_that_cannot_start_is_not_writable_and_does_not_fail_the_unlock() {
    let f = Fixture::new().await;
    std::fs::write(f.folder(), "a file where the folder belongs").unwrap();

    f.start().await;

    assert!(!status().writable);
    assert_eq!(status().session_id, None);
    assert_eq!(f.events().len(), 1, "the window is told");
}
