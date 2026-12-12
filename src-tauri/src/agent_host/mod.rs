//! The core of the remote agent host (spec 114): the message protocol between a controller and a
//! host, the host's sessions and transcript, and the controller's view of them. Nothing here talks
//! to a real agent or a real relay; four seams (clock, seal, relay, agent) are replaced in tests and
//! filled in by later steps (contracts/seams.md).
//!
//! `protocol`, `host` and `controller` are pure: no Tauri, no vault, no chat (research R1). The
//! `purity_tests` fail on an import that would tie them to the app, so that the headless host of a
//! later step can lift them into a crate of their own.

pub mod controller;
pub mod host;
pub mod protocol;

#[cfg(test)]
pub(crate) mod testing;

#[cfg(test)]
#[path = "purity_tests.rs"]
mod purity_tests;

#[cfg(test)]
#[path = "randomised_tests.rs"]
mod randomised;
