//! Linking a new installation to a vault (spec 024, user story 5,
//! research R11, contracts/sync-protocol.md `haex-link/1`).

pub mod address_classes;
mod applied;
pub mod code;
pub mod error;
pub mod host;
pub mod host_task;
pub mod join;
pub mod join_task;
pub mod meeting;
mod page_delay;
pub mod path_log;
pub mod path_watch;
pub mod paused;
pub mod pending;
pub mod rendezvous;
pub mod resume_host;
pub mod resume_join;
pub mod resume_loop;
pub mod resume_protocol;
pub mod resume_record;
pub mod status;
pub mod text;
mod trust;
pub mod wire;
