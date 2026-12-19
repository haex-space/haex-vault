//! The bounds of a WebSocket connection (spec 123 data-model.md §SocketConnection): what one
//! extension and the whole app may hold open, how large a message is, and how long a handshake or
//! a close may take. Nothing here depends on the extension's settings except the handshake time,
//! which the extension's own run-time limit may lower.

use std::time::Duration;

/// Connections one extension may have open (or opening) at once.
pub const PER_EXTENSION: usize = 8;
/// Connections all extensions together may have open (or opening) in the app.
pub const PER_HOST: usize = 64;
/// A message in either direction, decoded: 256 KiB.
pub const MAX_MESSAGE: usize = 256 * 1024;
/// Messages queued for sending on one connection before `send` fails.
pub const QUEUED_SENDS: usize = 32;
/// Received messages a frame may have unacknowledged before the host stops reading.
pub const WINDOW_MESSAGES: u64 = crate::extensions::flow::WINDOW;
/// Received bytes a frame may have unacknowledged before the host stops reading: 4 MiB.
pub const WINDOW_BYTES: u64 = 4 * 1024 * 1024;
/// How long the connect and the handshake may take, redirects included.
pub const HANDSHAKE: Duration = Duration::from_secs(30);
/// How long the host waits for the other side to answer its close frame.
pub const CLOSE_WAIT: Duration = Duration::from_secs(2);
/// Sub-protocol tokens an extension may offer, and the length of each.
pub const MAX_PROTOCOLS: usize = 16;
pub const MAX_PROTOCOL_BYTES: usize = 64;

/// With a full window and no acknowledgement for this long, the host closes the connection
/// (spec 123 FR-022): a page that has stopped acknowledging holds a connection and its buffers
/// for nothing.
pub const NO_ACK: Duration = Duration::from_secs(60);
/// How often the host sends a ping while the connection is open.
pub const PING_EVERY: Duration = Duration::from_secs(30);
/// How long the connection may stay without any frame from the peer, a pong included, before the
/// host closes it (spec 123 FR-023). Counted only while the host reads: a reader that waits for
/// room is the case of [`NO_ACK`].
pub const SILENT: Duration = Duration::from_secs(60);

/// The three idle times of a connection; the constants above, a shorter set in tests.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub no_ack: Duration,
    pub ping_every: Duration,
    pub silent: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            no_ack: NO_ACK,
            ping_every: PING_EVERY,
            silent: SILENT,
        }
    }
}
