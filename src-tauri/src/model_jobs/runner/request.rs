//! Builds the request for one candidate, asks the model and collects its answer, asks the user after a failure, and words failures without leaking provider text.

use super::super::candidates::Candidate;
use super::super::effort::Applied;
use super::super::job::Step;
use super::super::limits::MAX_RESULT_BYTES;
use super::super::model_source::ModelSource;
use super::super::trace;
use super::{Failed, Miss, Replace, FORMAT_SENTENCE};
use crate::adapters::types::{
    Attachment, AttachmentKind, ChatMessage, ChatRequest, ChatRole, Sampling, StreamChunk,
    StreamError,
};
use crate::adapters::AdapterError;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// The text the model reads besides the instruction: the input text, the part `handed` over from
/// an earlier step (as JSON), and the format.
pub(super) fn user_text(step: &Step, handed: Option<&str>) -> String {
    let schema = step.format.schema.to_string();
    step.input
        .text
        .iter()
        .map(String::as_str)
        .chain(handed)
        .chain([format!("{FORMAT_SENTENCE}\n{schema}").as_str()])
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The request for one candidate. No tools, ever (FR-026).
pub(crate) fn request(
    step: &Step,
    candidate: &Candidate,
    applied: &Applied,
    handed: Option<&str>,
) -> ChatRequest {
    let attachments = step
        .input
        .images
        .iter()
        .enumerate()
        .map(|(n, image)| Attachment {
            name: format!("image-{}", n + 1),
            kind: AttachmentKind::Image,
            media_type: image.mime_type.clone(),
            bytes: image.bytes.clone(),
        })
        .collect();
    let capabilities = candidate.model.capabilities.clone();
    let reasons = capabilities
        .as_ref()
        .and_then(|c| c.reasoning.as_ref())
        .is_some_and(|control| control.reasons());
    let switched_off = matches!(applied.option_id(), Some("none" | "off"));
    ChatRequest {
        model_id: candidate.model.remote_id.clone(),
        thread_id: None,
        system_prompt: Some(step.instruction.clone()),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: user_text(step, handed),
            attachments,
        }],
        reasoning_requested: reasons && !switched_off,
        max_new_tokens: Some(step.max_output_tokens),
        tools: Vec::new(),
        autonomy_mode: Default::default(),
        autonomy_deny: Default::default(),
        reasoning_option: applied.option_id().map(str::to_owned),
        capabilities,
        sampling: Sampling::Default,
    }
}

/// The message of a request that failed before the stream: never the body of the provider's
/// answer, which can echo the request (`contracts/bridge.md` §Ereignis).
pub(in super::super) fn start_failure(error: &AdapterError) -> String {
    match error {
        AdapterError::Status { status, .. } => {
            format!("the provider answered with status {status}")
        }
        AdapterError::InvalidCredentials => "invalid provider credentials".into(),
        AdapterError::Http { .. } => "the provider transport failed".into(),
        AdapterError::Parse { .. } => "the provider response could not be parsed".into(),
        AdapterError::Unavailable { .. } => "the provider is unavailable".into(),
        AdapterError::UntrustedCertificate { .. } => {
            "the provider certificate is not trusted".into()
        }
    }
}

/// Stream errors may contain provider response bodies. Keep their category, never their details:
/// the extension must not receive an answer body or arbitrary provider text.
pub(in super::super) fn stream_failure(error: &StreamError) -> &'static str {
    match error {
        StreamError::Validation(_) => "the provider response was invalid",
        StreamError::Model(_) => "the provider rejected the request",
        StreamError::Internal(_) => "the provider stream failed",
        StreamError::UnexpectedEnd => "the provider stream ended unexpectedly",
        StreamError::StartFailed(_) => "the model failed to start",
        StreamError::Transient(_) => "the provider is temporarily unavailable",
    }
}

/// Asks the model and collects its answer as text.
///
/// `started` is set immediately before the provider request begins so a caller can distinguish
/// cancellation before a request from cancellation while a request is in flight.
pub(super) async fn answer(
    source: &dyn ModelSource,
    candidate: &Candidate,
    request: ChatRequest,
    started: &AtomicBool,
) -> Result<String, Miss> {
    let adapter = source.adapter(&candidate.model).map_err(|_| {
        trace::failed(
            &candidate.model,
            "adapter",
            "the model adapter is unavailable",
        );
        Miss::Unavailable("the model adapter is unavailable".into())
    })?;
    started.store(true, Ordering::Release);
    let mut stream = adapter.stream_chat(request).await.map_err(|error| {
        trace::failed(&candidate.model, "start", &start_failure(&error));
        Miss::Unavailable(start_failure(&error))
    })?;
    let mut text = String::new();
    let mut cut = false;
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(StreamChunk::Delta { content, .. }) => {
                text.push_str(&content);
                if text.len() > MAX_RESULT_BYTES {
                    return Err(Miss::Unusable("too long".into()));
                }
            }
            // The request offered no tool; a model that calls one anyway gave no answer.
            Ok(StreamChunk::ToolCalls(_)) => return Err(Miss::Unusable("tool call".into())),
            Ok(StreamChunk::AgentActivity { .. }) => {}
            Ok(StreamChunk::Done {
                finish_reason,
                completion_tokens,
                ..
            }) => {
                trace::ended(
                    &candidate.model,
                    finish_reason.as_deref(),
                    completion_tokens,
                );
                cut = trace::cut_off(finish_reason.as_deref());
                break;
            }
            Err(error) => {
                trace::failed(&candidate.model, "stream", stream_failure(&error));
                return Err(Miss::Unavailable(stream_failure(&error).into()));
            }
        }
    }
    if cut {
        return Err(Miss::Unusable("cut off at the output limit".into()));
    }
    Ok(text)
}

/// The user's answer to the question after a failure, with the time it took added to `deadline`.
pub(super) async fn ask_user(
    replace: &dyn Replace,
    step: &Step,
    failed: &Failed,
    tried: &[String],
    cancel: &CancellationToken,
    deadline: &mut Instant,
) -> Option<Candidate> {
    let asked_at = Instant::now();
    let chosen = replace.replacement(step, failed, tried, cancel).await;
    *deadline += asked_at.elapsed();
    chosen
}
