//! The handler of `haex-link-resume/1` on the main device's endpoint (spec 106, research R4, R8,
//! contracts/wire.md).
//!
//! It is registered with the node's other protocols and costs nothing while idle. A connection
//! first needs a place in the throttle that the extension channel's admission uses too
//! ([`Throttle`]): too many attempts from one endpoint id, or too many exchanges at once, are
//! closed before any MAC is computed. [`ResumeHost`] does the exchange; everything that does not
//! check ends with the connection closed and no message sent, so a stranger learns nothing about
//! which links exist.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iroh::endpoint::Connection;
use iroh::protocol::{AcceptError, ProtocolHandler};

use crate::extensions::peers::throttle::Throttle;
use crate::sync::connections::selected_route;
use crate::sync::endpoint::NodeTasks;
use crate::sync::link::error::LinkError;
use crate::sync::link::host_task::now_ms;
use crate::sync::link::path_log::{LinkTimings, Outcome, PathTimeline};
use crate::sync::link::resume_host::{ResumeHost, ResumeProgress, Resumed};
use crate::sync::link::wire::FRAME_TIMEOUT;

/// The close code of a refused or failed continuation.
const REFUSED: u32 = 1;
/// A temporary throttle rejection does not count as a refusal of the paused link.
const THROTTLED: u32 = 2;
/// How long the new device gets to read the last message before this side closes.
const CLOSE_GRACE: Duration = Duration::from_secs(3);

/// What a continuation tells the rest of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResumeEvent {
    /// How far a continued link has come.
    Progress(ResumeProgress),
    /// A link was continued to its end and its device is on the list now.
    Linked(Resumed),
    /// A continuation ended without linking; the link stays paused.
    Ended { link_id: Option<[u8; 32]> },
}

type Sink = Arc<dyn Fn(ResumeEvent) + Send + Sync>;

/// Where the events go. The handler is built before the runtime that shows them exists, so the
/// sink is set afterwards; events before that are dropped.
#[derive(Default)]
pub struct ResumeEvents(Mutex<Option<Sink>>);

impl ResumeEvents {
    pub fn set(&self, sink: Sink) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(sink);
    }

    fn emit(&self, event: ResumeEvent) {
        let sink = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(sink) = sink {
            sink(event);
        }
    }
}

/// The protocol handler.
#[derive(Clone)]
pub struct ResumeProtocol {
    host: Arc<ResumeHost>,
    throttle: Throttle,
    tasks: NodeTasks,
    events: Arc<ResumeEvents>,
}

impl std::fmt::Debug for ResumeProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResumeProtocol").finish_non_exhaustive()
    }
}

impl ResumeProtocol {
    pub fn new(host: Arc<ResumeHost>, tasks: NodeTasks, events: Arc<ResumeEvents>) -> Self {
        Self {
            host,
            throttle: Throttle::default(),
            tasks,
            events,
        }
    }
}

impl ProtocolHandler for ResumeProtocol {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        // Tracked like the sync sessions: the router drops this future at its shutdown, the
        // node's shutdown waits for the tracker.
        self.tasks.tracker.spawn(self.clone().handle(connection));
        Ok(())
    }
}

impl ResumeProtocol {
    async fn handle(self, connection: Connection) {
        let endpoint = *connection.remote_id().as_bytes();
        // Before any work: a stranger's repeated attempts cost a counter, not a MAC.
        let Some(_place) = self.throttle.handshake(endpoint, Instant::now()) else {
            connection.close(THROTTLED.into(), b"");
            return;
        };
        let streams = tokio::time::timeout(FRAME_TIMEOUT, connection.accept_bi()).await;
        let Ok(Ok((mut send, mut recv))) = streams else {
            return refuse(&connection);
        };
        let started = Instant::now();
        let mut timings = LinkTimings::default();
        let events = Arc::clone(&self.events);
        let mut reported_link_id = None;
        let result = self
            .host
            .serve(
                &mut send,
                &mut recv,
                endpoint,
                now_ms(),
                |progress| {
                    reported_link_id = Some(progress.link_id);
                    events.emit(ResumeEvent::Progress(progress));
                },
                &mut timings,
            )
            .await;
        let mut path = PathTimeline::default();
        if let Some(route) = selected_route(&connection) {
            path.observe(started.elapsed(), &route.path);
        }
        let outcome = if result.is_ok() {
            Outcome::Linked
        } else {
            Outcome::Failed
        };
        log::info!(
            "{}",
            timings.line("resuming, hosting", outcome, started.elapsed(), &path)
        );
        match result {
            Ok(resumed) => {
                let _ = send.finish();
                // The new device closes when it has read the end; closing at once can drop it.
                let _ = tokio::time::timeout(CLOSE_GRACE, connection.closed()).await;
                connection.close(0u32.into(), b"done");
                self.events.emit(ResumeEvent::Linked(resumed));
            }
            Err(LinkError::Refused) => {
                refuse(&connection);
                if let Some(link_id) = reported_link_id {
                    self.events.emit(ResumeEvent::Ended {
                        link_id: Some(link_id),
                    });
                }
            }
            Err(error) => {
                log::info!("sync: a continued link ended without linking: {error}");
                refuse(&connection);
                if let Some(link_id) = reported_link_id {
                    self.events.emit(ResumeEvent::Ended {
                        link_id: Some(link_id),
                    });
                }
            }
        }
    }
}

/// Closes the connection without a message.
fn refuse(connection: &Connection) {
    connection.close(REFUSED.into(), b"");
}
