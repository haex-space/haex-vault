use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::consent::CallEnding;
use super::mail_names::MailNames;
use super::runner::{app_registry, run_everyday, Profile, MAX_STEPS};
use super::scoring::End;
use super::test_support::{concrete_args, one_request, request_with, tool_results, with_required};
use super::{
    embedded_mail_tools, embedded_set, embedded_world, load_set, ArgMatch, Expectation,
    MAIL_TOOLS_SOURCE,
};
use crate::adapters::types::{ChatMessage, ChatRole, StreamChunk};
use crate::chat::eval::embedded_tools;
use crate::chat::eval::testing::{calls, Scripted};
use crate::chat::turn::guard::{seen_text, turn_away};

#[path = "runner_errors_tests.rs"]
mod errors;
#[path = "runner_guard_tests.rs"]
mod guard;
#[path = "runner_offers_tests.rs"]
mod offers;
#[path = "runner_tool_calls_tests.rs"]
mod tool_calls;

struct Failing;

#[async_trait::async_trait]
impl crate::adapters::ProviderAdapter for Failing {
    async fn list_models(
        &self,
    ) -> Result<Vec<crate::adapters::ProviderModel>, crate::adapters::AdapterError> {
        Ok(Vec::new())
    }

    async fn stream_chat(
        &self,
        _req: crate::adapters::types::ChatRequest,
    ) -> Result<crate::adapters::types::AdapterStream, crate::adapters::AdapterError> {
        Err(crate::adapters::AdapterError::Parse {
            reason: "the prompt does not fit the context".to_owned(),
        })
    }
}

/// A server that accepted the request and never answers.
struct Stalled;

#[async_trait::async_trait]
impl crate::adapters::ProviderAdapter for Stalled {
    async fn list_models(
        &self,
    ) -> Result<Vec<crate::adapters::ProviderModel>, crate::adapters::AdapterError> {
        Ok(Vec::new())
    }

    async fn stream_chat(
        &self,
        _req: crate::adapters::types::ChatRequest,
    ) -> Result<crate::adapters::types::AdapterStream, crate::adapters::AdapterError> {
        std::future::pending().await
    }
}
