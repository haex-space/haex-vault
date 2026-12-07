//! The host side: sessions, the transcript store, the command intake (spec 114, later slices).

pub mod agent;
pub mod commands;
pub mod config;
pub mod handlers_read;
pub mod log;
pub mod outbox;
pub mod session_store;
pub mod sessions;
pub mod store;
pub mod store_schema;

#[cfg(test)]
#[path = "events_flow_tests.rs"]
mod events_flow;
