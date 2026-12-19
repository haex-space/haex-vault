//! WebSocket connections of extensions (spec 123 US1, US4, US5): the host opens the connection
//! to an address it checked, reads it only as fast as the owning frame acknowledges what it got,
//! and ends it with whatever its owner depends on. The extension sees four bridge calls and
//! three events; what runs on the other side is its own business.

mod connection;
pub mod limits;
pub mod methods;
pub mod registry;
mod writer;

#[cfg(test)]
#[path = "sockets_close_tests.rs"]
mod close_tests;
#[cfg(test)]
#[path = "sockets_dial_tests.rs"]
mod dial_tests;
#[cfg(test)]
#[path = "sockets_end_tests.rs"]
mod end_tests;
#[cfg(test)]
#[path = "sockets_flow_tests.rs"]
mod flow_tests;
#[cfg(test)]
#[path = "sockets_idle_tests.rs"]
mod idle_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
#[path = "sockets_tests.rs"]
mod tests;

pub use registry::SocketState;

use limits::{WINDOW_BYTES, WINDOW_MESSAGES};

use super::flow::Flow;

/// The flow of one connection: 32 messages or 4 MiB, never bypassed (research R6).
fn flow() -> Flow {
    Flow::with_window(WINDOW_MESSAGES, WINDOW_BYTES).strict()
}
