//! A pause before every page of the first exchange of a link, for the e2e suite only (spec 106, T071).
//! A continuation after a break is not held back again (`host::send_snapshot`).
//!
//! The vault of a scenario fits one page, so without a pause there is no moment in which a scenario
//! could cut the connection mid-transfer. `HAEX_E2E_LINK_PAGE_DELAY_MS` holds each page back that many
//! milliseconds; a release build ignores the variable (the way `HAEX_E2E_MARKETPLACE_URL` is read).

use std::time::Duration;

/// The variable that names the delay in milliseconds.
const VARIABLE: &str = "HAEX_E2E_LINK_PAGE_DELAY_MS";

/// The delay `value` asks for, and only in a debug build; an empty, zero or unreadable value asks for none.
fn delay_for(debug_build: bool, value: Option<&str>) -> Option<Duration> {
    if !debug_build {
        return None;
    }
    let millis: u64 = value?.trim().parse().ok()?;
    (millis > 0).then(|| Duration::from_millis(millis))
}

/// Waits the delay the environment asks for; returns at once when it asks for none.
pub(super) async fn wait() {
    let value = std::env::var(VARIABLE).ok();
    if let Some(delay) = delay_for(cfg!(debug_assertions), value.as_deref()) {
        tokio::time::sleep(delay).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_debug_build_waits_as_long_as_the_variable_says() {
        assert_eq!(
            delay_for(true, Some(" 1500 ")),
            Some(Duration::from_millis(1500))
        );
    }

    #[test]
    fn a_release_build_ignores_the_variable() {
        assert_eq!(delay_for(false, Some("1500")), None);
    }

    #[test]
    fn nothing_zero_or_unreadable_asks_for_no_delay() {
        for value in [None, Some(""), Some("0"), Some("soon"), Some("-5")] {
            assert_eq!(delay_for(true, value), None, "{value:?}");
        }
    }
}
