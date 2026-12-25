//! The host side: sessions, the transcript store, the command intake (spec 114, later slices).

pub mod agent;
pub mod blobs;
pub mod commands;
pub mod config;
pub mod control_queue;
pub mod copies;
pub mod handlers_read;
pub mod handlers_write;
pub mod held;
pub mod hxcf;
pub mod input;
pub mod log;
pub mod machine_answer;
pub mod outbox;
pub mod output_store;
pub mod outputs;
pub mod recovery;
pub mod request_store;
pub mod requests;
pub mod results;
pub mod session_store;
pub mod sessions;
pub mod store;
pub mod store_schema;
pub mod unlisted;

#[cfg(test)]
#[path = "events_flow_tests.rs"]
mod events_flow;

#[cfg(test)]
#[path = "commands_matrix_tests.rs"]
mod commands_matrix;

#[cfg(test)]
#[path = "multi_session_tests.rs"]
mod multi_session;

#[cfg(test)]
#[path = "restart_tests.rs"]
mod restart;

#[cfg(test)]
#[path = "nonce_tests.rs"]
mod nonce;

#[cfg(test)]
#[path = "output_tests.rs"]
mod output;

#[cfg(test)]
#[path = "store_failure_tests.rs"]
mod store_failure;

#[cfg(test)]
#[path = "outdated_tests.rs"]
mod outdated;
