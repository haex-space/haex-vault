//! The model port of haex-brain over the model of the running turn (haex-brain T088, its
//! `contracts/host-ports.md`): one request without tools, answered as text. The model is the one the
//! user chose for the conversation, so nothing goes to a provider that does not already see it.
//!
//! The settings are what is asked for: the local engine decodes greedily at temperature 0, while a
//! provider samples as it does by default.

use std::time::Duration;

use brain_core::error::PortError;
use brain_core::model_identity::ModelIdentity;
use brain_core::ports::PortResult;
use brain_run::ports::{ModelAnswer, ModelPort, ModelRequest, ModelSettings};
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;

use crate::adapters::types::{ChatMessage, ChatRequest, ChatRole, Sampling, StreamChunk};
use crate::chat::tools::turn_model::TurnModel;
use crate::model_jobs::{cut_off, start_failure, stream_failure};

#[cfg(test)]
#[path = "model_port_tests.rs"]
mod tests;

/// How the intake asks: the likeliest answer, and room for the longest structure.
pub const SETTINGS: ModelSettings = ModelSettings {
    temperature: 0.0,
    seed: None,
    max_output_tokens: 2048,
};

/// How long one answer may take; a local model without a graphics card needs a minute or more.
const ANSWER_LIMIT: Duration = Duration::from_secs(180);

/// The turn's model with the identity its outputs are recorded under. It blocks, so it is used off
/// the async runtime.
pub struct TurnModelPort {
    pub model: TurnModel,
    pub identity: ModelIdentity,
    pub runtime: Handle,
    pub cancel: CancellationToken,
}

impl TurnModelPort {
    fn request(&self, request: &ModelRequest) -> ChatRequest {
        ChatRequest {
            model_id: self.model.request_model_id.clone(),
            thread_id: None,
            system_prompt: Some(request.instructions.to_owned()),
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: request.data_text(),
                attachments: Vec::new(),
            }],
            reasoning_requested: false,
            max_new_tokens: Some(request.settings.max_output_tokens as usize),
            tools: Vec::new(),
            autonomy_mode: Default::default(),
            autonomy_deny: Default::default(),
            reasoning_option: None,
            capabilities: None,
            sampling: if request.settings.temperature == 0.0 {
                Sampling::Deterministic
            } else {
                Sampling::Default
            },
        }
    }

    /// The whole answer. The failures name no text of the provider, which can echo the request.
    async fn ask(&self, request: ChatRequest) -> Result<String, String> {
        let stream = self.model.adapter.stream_chat(request).await;
        let mut stream = stream.map_err(|error| start_failure(&error))?;
        let mut text = String::new();
        while let Some(chunk) = stream.next().await {
            match chunk.map_err(|error| stream_failure(&error))? {
                StreamChunk::Delta { content, .. } => text.push_str(&content),
                StreamChunk::ToolCalls(_) => {
                    return Err("the model called a tool instead of answering".into())
                }
                StreamChunk::AgentActivity { .. } => {}
                StreamChunk::Done { finish_reason, .. } => {
                    if cut_off(finish_reason.as_deref()) {
                        return Err("the answer was cut off at the output limit".into());
                    }
                    return Ok(text);
                }
            }
        }
        Err("the answer ended before it was complete".into())
    }
}

impl ModelPort for TurnModelPort {
    fn complete(&self, request: &ModelRequest) -> PortResult<ModelAnswer> {
        let request = self.request(request);
        let answer = self.runtime.block_on(async {
            tokio::select! {
                biased;
                () = self.cancel.cancelled() => Err("cancelled".to_owned()),
                answer = tokio::time::timeout(ANSWER_LIMIT, self.ask(request)) => answer
                    .unwrap_or_else(|_| Err("the model did not answer in time".into())),
            }
        });
        Ok(ModelAnswer {
            text: answer.map_err(|detail| PortError::Failed {
                port: "ModelPort",
                detail,
            })?,
            identity: self.identity.clone(),
        })
    }
}
