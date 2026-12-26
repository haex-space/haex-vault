//! What one side of a link saw, as one line of the diagnostic log (spec 106, FR-009, research R2).
//!
//! The link is slow for one of a few reasons that cannot be told apart by looking: the path may
//! stay a relay, the pages may wait for the other side, or applying a page may be the slow part.
//! [`LinkTimings`] and [`PathTimeline`] hold the numbers (pure values, so they test without a
//! network), and [`LinkTimings::line`] renders them when a link ends, either way. A line carries
//! counts, durations and class names only: no key, no address, no host name (spec 098).

use std::time::Duration;

use crate::sync::connections::ConnectionPath;
use crate::sync::link::address_classes::AddressClasses;

/// How a link ended, as the line names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Linked,
    Declined,
    Failed,
}

impl Outcome {
    fn word(self) -> &'static str {
        match self {
            Self::Linked => "linked",
            Self::Declined => "declined",
            Self::Failed => "failed",
        }
    }
}

/// The numbers of one side of one link.
///
/// `waited` is the time spent idle for the other side (the joining side: for the next frame; the
/// main device: for the page to be confirmed), `worked` the time spent on the pages here (the
/// joining side: applying them; the main device: writing them). A slow network and a slow disk
/// or processor are told apart by which of the two is large.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LinkTimings {
    /// Time from the start of this side to its first page.
    pub first_page: Option<Duration>,
    pub pages: u64,
    pub bytes: u64,
    pub waited: Duration,
    pub worked: Duration,
}

impl LinkTimings {
    /// Notes that the first page was reached `after` the start; later calls change nothing.
    pub fn first_page(&mut self, after: Duration) {
        self.first_page.get_or_insert(after);
    }

    /// Adds one page of `bytes` that took `waited` of waiting and `worked` of work.
    pub fn page(&mut self, bytes: u64, waited: Duration, worked: Duration) {
        self.pages += 1;
        self.bytes += bytes;
        self.waited += waited;
        self.worked += worked;
    }

    /// The line for the log: `side` is "joining" or "hosting", `elapsed` the whole link.
    pub fn line(
        &self,
        side: &str,
        outcome: Outcome,
        elapsed: Duration,
        path: &PathTimeline,
    ) -> String {
        let first = match self.first_page {
            Some(after) => format!("first page after {}", seconds(after)),
            None => "no page".to_string(),
        };
        format!(
            "sync: link ({side}) {}: {} bytes in {} pages over {}; {first}; {}; \
             waited {} for the other side, worked {} on the pages",
            outcome.word(),
            self.bytes,
            self.pages,
            seconds(elapsed),
            path.summary(),
            seconds(self.waited),
            seconds(self.worked),
        )
    }
}

/// How the path of the link connection developed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PathTimeline {
    /// When the path first was local or on the internet, and which of the two.
    first_direct: Option<(Duration, &'static str)>,
    /// Whether any path was seen at all.
    seen: bool,
    /// The latest path state, including a missing observation.
    current: PathState,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum PathState {
    Direct,
    Relay,
    #[default]
    None,
}

impl PathTimeline {
    /// Notes the path `path` seen `at` after the connection.
    pub fn observe(&mut self, at: Duration, path: &ConnectionPath) {
        let class = match path {
            ConnectionPath::Local => Some("local"),
            ConnectionPath::Internet => Some("internet"),
            ConnectionPath::Relay { .. } | ConnectionPath::None => None,
        };
        self.seen |= !matches!(path, ConnectionPath::None);
        self.current = match path {
            ConnectionPath::Local | ConnectionPath::Internet => PathState::Direct,
            ConnectionPath::Relay { .. } => PathState::Relay,
            ConnectionPath::None => PathState::None,
        };
        if let (None, Some(class)) = (self.first_direct, class) {
            self.first_direct = Some((at, class));
        }
    }

    /// Whether the path is direct now.
    pub fn is_direct(&self) -> bool {
        self.current == PathState::Direct
    }

    /// The path in words for the line.
    pub fn summary(&self) -> String {
        match (self.first_direct, self.current, self.seen) {
            (Some((at, class)), PathState::Direct, _) => {
                format!("path {class} after {}", seconds(at))
            }
            (Some((at, class)), PathState::Relay, _) => {
                format!("path {class} after {}, now a relay", seconds(at))
            }
            (Some((at, class)), PathState::None, _) => {
                format!("path {class} after {}, now unavailable", seconds(at))
            }
            (None, PathState::Relay, _) => "path stayed a relay".to_string(),
            (None, PathState::None, true) => "path unavailable".to_string(),
            (None, PathState::None, false) => "no path seen".to_string(),
            (None, PathState::Direct, _) => unreachable!("a direct path sets first_direct"),
        }
    }
}

/// The line for a path that is still a relay a few seconds after the connection (FR-009): how many
/// direct addresses the other device offered and of which classes, the classes of this device's
/// own addresses, whether this endpoint listens on one address only and which iroh-Relays are in
/// use and whether the system lets the app use the local network (FR-023), the settings that decide whether a direct path can form at all.
pub fn relay_reason(
    offered: &AddressClasses,
    own: &AddressClasses,
    bound_to_one_address: bool,
    relays: &str,
    local_network: &str,
) -> String {
    format!(
        "sync: link path is still a relay after 5 s: {} direct addresses offered ({}), \
         this device has {} ({}), endpoint bound to one address: {}, iroh-Relays: {relays}, \
         local network permission: {local_network}",
        offered.total(),
        offered.describe(),
        own.total(),
        own.describe(),
        if bound_to_one_address { "yes" } else { "no" },
    )
}

/// Seconds with one decimal.
fn seconds(duration: Duration) -> String {
    format!("{:.1} s", duration.as_secs_f64())
}

#[cfg(test)]
#[path = "path_log_tests.rs"]
mod tests;
