//! The bridge between extension frames and haex-vault (ADR-0004 direction B, research R14): frame
//! sessions, the allowlist of bridge methods and events to frames.

mod allowlist;
pub mod backend_methods;
pub mod blocking;
pub mod database;
pub mod dispatch;
pub mod events;
pub mod frames;
pub mod header;
pub mod header_icons;
pub(crate) mod header_validate;
pub mod methods;
pub(crate) mod model_jobs;
pub(crate) mod openers;
mod dialog_consent;
mod permission_consent;
pub mod permissions;

#[cfg(test)]
mod header_set_tests;
#[cfg(test)]
mod header_tests;
#[cfg(test)]
mod model_access_tests;
#[cfg(test)]
mod model_jobs_ask_tests;
#[cfg(test)]
mod model_jobs_capabilities_tests;
#[cfg(test)]
mod model_jobs_consent_tests;
#[cfg(test)]
mod model_jobs_local_tests;
#[cfg(test)]
mod model_jobs_page_tests;
#[cfg(test)]
mod model_jobs_run_tests;
#[cfg(test)]
mod model_jobs_steps_tests;
#[cfg(test)]
mod model_jobs_storage_tests;
#[cfg(test)]
mod model_jobs_tests;
#[cfg(test)]
mod openers_tests;

#[cfg(test)]
mod backend_methods_tests;

#[cfg(test)]
mod backend_call_tests;
