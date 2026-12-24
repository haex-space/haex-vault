//! The checks of a local model's output format (spec 113): fixed requests against the loaded model,
//! run once before the model is offered in the chat, that find a tool call left as text, thinking left
//! in the answer, or an answer lost after a tool result. A failed check is a finding only: it never
//! changes what the chat offers the model.
//!
//! `store` holds the rows and works in every build. The checks themselves read the output formats of
//! the llama.cpp engine, so `requests`, `verdict`, `run` and `gate` exist with the `llm-llamacpp`
//! feature only.

pub mod commands;
#[cfg(feature = "llm-llamacpp")]
pub mod gate;
#[cfg(feature = "llm-llamacpp")]
pub(crate) mod requests;
#[cfg(feature = "llm-llamacpp")]
pub mod run;
pub mod store;
#[cfg(feature = "llm-llamacpp")]
pub mod verdict;

use std::sync::Mutex;

use tokio_util::sync::CancellationToken;

use crate::locks::lock_or_recover;
use store::Check;

/// The version of the checks themselves: the fixed texts, the example tool, the caps and the rules that
/// read an answer. Bump it with any change to one of them; stored results of an older version no longer
/// hold (the version of the engine's output support is `OUTPUT_SUPPORT_VERSION` of the formats).
pub const CHECK_SUITE_VERSION: u32 = 1;

/// The checks this build asks, in order. The store knows more names than a build runs.
pub const SUITE: [Check; 1] = [Check::ToolCall];

/// The token that ends the checks of the load that is running: "Skip" cancels it. One run at a time,
/// because the load holds the engine exclusively.
#[derive(Default)]
pub struct ModelCheckState {
    running: Mutex<Option<CancellationToken>>,
}

impl ModelCheckState {
    /// Starts a run: ends the one still registered and hands out the token "Skip" will cancel.
    pub fn begin(&self) -> CancellationToken {
        let token = CancellationToken::new();
        let previous = lock_or_recover(&self.running).replace(token.clone());
        if let Some(previous) = previous {
            previous.cancel();
        }
        token
    }

    /// Ends the running checks, if any; they keep the results that finished. Idempotent.
    pub fn skip(&self) {
        let token = lock_or_recover(&self.running).take();
        if let Some(token) = token {
            token.cancel();
        }
    }

    /// The run is over: nothing is left to skip.
    pub fn end(&self) {
        lock_or_recover(&self.running).take();
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod mod_tests;
