//! Chat runtime and Tauri commands.
//!
//! Provider-backed chat is available in every build. Local GGUF loading
//! is feature-gated behind `llm-llamacpp`.

pub mod action_commands;
pub mod approvals;
pub mod attachments;
pub mod choices;
pub mod commands;
pub mod compact;
pub mod default_model;
pub(crate) mod delegate_context;
pub mod eval;
pub mod events;
pub mod inject_commands;
pub mod local_model;
pub mod model_checks;
#[cfg(feature = "llm-llamacpp")]
mod model_integrity;
pub mod model_loading;
pub mod model_lock;
pub mod pasted_attachments;
pub mod peer;
pub mod reply_language;
pub mod search;
pub mod send;
pub mod send_admission;
pub mod session;
pub mod thread_commands;
pub mod tools;
pub mod turn;
pub mod turn_control;
pub(crate) mod turn_model;
pub mod turn_slots;

#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod turn_model_tests;
