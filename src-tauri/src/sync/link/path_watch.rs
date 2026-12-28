//! Watches the path of the link connection for the diagnostic log (spec 106, FR-009).
//!
//! The registry of spec 106 B1 knows the selected path of every connection. A link is short, so
//! one task polls it a few times a second for the length of the link and keeps a
//! [`PathTimeline`]; no feature reads a path itself. Five seconds after the connection, a path
//! that is still not direct gets the line that says why it may be ([`relay_reason`]).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::RelayMode;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::locks::lock_or_recover;
use crate::sync::connections::{ConnectionPath, ConnectionRegistry, Purpose};
use crate::sync::keys;
use crate::sync::link::address_classes::AddressClasses;
use crate::sync::link::path_log::{relay_reason, PathTimeline};

/// How often the registry is read.
const POLL: Duration = Duration::from_millis(200);
/// How long after the connection a relay path is reported with its reason.
const RELAY_REPORT_AFTER: Duration = Duration::from_secs(5);

/// What decides whether a direct path can form, for [`relay_reason`].
#[derive(Debug, Clone)]
pub struct DirectContext {
    /// Direct addresses of the other device that this side knows (the host: those the meeting
    /// carried; the new device: those its own endpoint offered), by class.
    pub offered: AddressClasses,
    /// The direct addresses this device's own endpoint has, by class.
    pub own: AddressClasses,
    /// Whether this endpoint listens on one address only (`app_bind_addr`).
    pub bound_to_one_address: bool,
    /// Which iroh-Relays are in use, in words (`relay_mode_name`, or a count).
    pub relays: String,
}

/// The relay mode as a word for the log.
pub fn relay_mode_name(mode: &RelayMode) -> &'static str {
    match mode {
        RelayMode::Disabled => "disabled",
        RelayMode::Default => "default",
        RelayMode::Custom(_) => "custom",
        _ => "other",
    }
}

/// A running watch of one link connection; [`PathWatch::finish`] stops it.
pub struct PathWatch {
    timeline: Arc<Mutex<PathTimeline>>,
    task: JoinHandle<()>,
}

impl PathWatch {
    /// Starts watching the link connection to `remote` on `connections`.
    pub fn start(
        connections: Arc<ConnectionRegistry>,
        remote: [u8; 32],
        context: DirectContext,
    ) -> Self {
        let timeline = Arc::new(Mutex::new(PathTimeline::default()));
        let shared = Arc::clone(&timeline);
        let task = tokio::spawn(async move {
            let started = Instant::now();
            let remote_hex = keys::hex(&remote);
            let mut reported = false;
            loop {
                let path = connections
                    .entries_of(Some(&remote))
                    .into_iter()
                    .find(|entry| entry.purpose == Purpose::Link && entry.remote_id == remote_hex)
                    .map(|entry| entry.path)
                    .unwrap_or(ConnectionPath::None);
                let at = started.elapsed();
                let direct = {
                    let mut timeline = lock_or_recover(&shared);
                    timeline.observe(at, &path);
                    timeline.is_direct()
                };
                if !reported && !direct && at >= RELAY_REPORT_AFTER {
                    reported = true;
                    if matches!(path, ConnectionPath::Relay { .. }) {
                        log::info!(
                            "{}",
                            relay_reason(
                                &context.offered,
                                &context.own,
                                context.bound_to_one_address,
                                &context.relays,
                                crate::system_permissions::local_network_word().await,
                            )
                        );
                    }
                }
                tokio::time::sleep(POLL).await;
            }
        });
        Self { timeline, task }
    }

    /// Stops watching and returns what was seen.
    pub fn finish(self) -> PathTimeline {
        self.task.abort();
        lock_or_recover(&self.timeline).clone()
    }
}

impl Drop for PathWatch {
    fn drop(&mut self) {
        self.task.abort();
    }
}
