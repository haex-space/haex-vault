//! The device self-test (spec 111): checks that run inside the running vault on a real device and
//! report what works and what does not.
//!
//! Which vault may run it is decided before anything is read ([`eligibility`]): the published test
//! vault (stage B) or a vault the person declared ([`declaration`]). The state, the runs and the
//! results live in three `_no_sync` tables of the vault file ([`store`]); nothing here writes to a
//! table that syncs. One run at a time ([`guard`]).

pub mod bundle;
pub mod cleanup;
pub mod commands;
pub mod declaration;
pub mod eligibility;
pub mod extension_backend;
pub mod extension_buffers;
pub mod extension_discovery;
pub mod extension_files;
pub mod extension_suite;
pub mod guard;
pub mod host;
pub mod owner;
pub mod published;
pub mod report;
pub mod run_commands;
pub mod run_log;
pub mod run_ops;
pub mod runner;
pub mod runner_extensions;
pub mod store;
pub mod suite;
pub mod suites;
pub mod sync_digest;
pub mod vault_builder;
pub mod window_checks;

/// The kind of the runs, results and saved reports in the registry of spec 112.
pub const KIND: &str = "self-test";

/// One result as it arrives: `{ runId, result }`.
pub const EVENT_PROGRESS: &str = "selftest://progress";
/// A run started, ended, was stopped or was found interrupted: `{ runId, state }`.
pub const EVENT_STATE: &str = "selftest://state";
/// The checks the window has to run itself: `{ runId, checks }`.
pub const EVENT_WINDOW_CHECKS: &str = "selftest://window-checks";

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod bundle_tests;
#[cfg(test)]
#[path = "cleanup_tests.rs"]
mod cleanup_tests;
#[cfg(test)]
#[path = "commands_tests.rs"]
mod commands_tests;
#[cfg(test)]
#[path = "declaration_tests.rs"]
mod declaration_tests;
#[cfg(test)]
#[path = "eligibility_tests.rs"]
mod eligibility_tests;
#[cfg(test)]
#[path = "extension_backend_tests.rs"]
mod extension_backend_tests;
#[cfg(test)]
#[path = "extension_buffers_tests.rs"]
mod extension_buffers_tests;
#[cfg(test)]
#[path = "extension_discovery_tests.rs"]
mod extension_discovery_tests;
#[cfg(test)]
#[path = "extension_files_tests.rs"]
mod extension_files_tests;
#[cfg(test)]
#[path = "extension_suite_tests.rs"]
mod extension_suite_tests;

#[cfg(test)]
#[path = "guard_tests.rs"]
mod guard_tests;
#[cfg(test)]
#[path = "host_tests.rs"]
mod host_tests;
#[cfg(test)]
#[path = "measurement_tests.rs"]
mod measurement_tests;
#[cfg(test)]
#[path = "owner_tests.rs"]
mod owner_tests;
#[cfg(test)]
#[path = "published_permission_tests.rs"]
mod published_permission_tests;
#[cfg(test)]
#[path = "published_refusals_tests.rs"]
mod published_refusals_tests;
#[cfg(test)]
#[path = "report_content_tests.rs"]
mod report_content_tests;
#[cfg(test)]
#[path = "report_tests.rs"]
mod report_tests;
#[cfg(test)]
#[path = "run_ops_selection_tests.rs"]
mod run_ops_selection_tests;
#[cfg(test)]
#[path = "run_ops_tests.rs"]
mod run_ops_tests;
#[cfg(test)]
#[path = "runner_extension_tests.rs"]
mod runner_extension_tests;
#[cfg(test)]
#[path = "runner_sync_proof_tests.rs"]
mod runner_sync_proof_tests;
#[cfg(test)]
#[path = "runner_tests.rs"]
mod runner_tests;
#[cfg(test)]
#[path = "store_tests.rs"]
mod store_tests;
#[cfg(test)]
#[path = "suite_tests.rs"]
mod suite_tests;
#[cfg(test)]
#[path = "sync_digest_tests.rs"]
mod sync_digest_tests;
#[cfg(test)]
#[path = "test_support.rs"]
pub(crate) mod test_support;
#[cfg(test)]
#[path = "window_checks_tests.rs"]
mod window_checks_tests;
