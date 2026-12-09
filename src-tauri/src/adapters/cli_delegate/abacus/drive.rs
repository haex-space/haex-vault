//! Reads the program's lines and turns them into stream frames until the run ends.

use super::super::autonomy::{ApprovalRequestPayload, AutonomyMode};
use super::super::{approval_bridge, DelegateChatContext, DelegateVendor};
use super::{
    approval_answer, parse_line, permission_mode, unsupported_answer, write_line, Line,
    EVENT_OWN_WEB,
};
use crate::adapters::types::{StreamChunk, StreamError};
use serde_json::json;
use std::path::Path;
use std::time::Instant;
use tokio::io::{BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// How the reading of the program's output ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// A `result` line ended the turn normally.
    Finished,
    /// A `result` line, a refusal or a cancel ended the turn and the stream has its last frame.
    Done,
    /// The output ended without a `result`.
    Ended,
}

/// Reads the program's lines, turns them into stream frames and answers its approval requests,
/// until the turn ends.
#[allow(clippy::too_many_arguments)]
pub(super) async fn drive(
    stdin: &mut ChildStdin,
    lines: &mut Lines<BufReader<ChildStdout>>,
    first: Option<String>,
    tx: &mpsc::UnboundedSender<Result<StreamChunk, StreamError>>,
    cancel: &CancellationToken,
    context: &DelegateChatContext,
    thread_id: Option<uuid::Uuid>,
    workspace_root: &Path,
    // A served mode (`Standard` or `Ungated`).
    mode: AutonomyMode,
) -> Outcome {
    let start = Instant::now();
    let mut ttft_ms = None;
    let mut streamed = false;
    let mut mode_confirmed = false;
    let mut own_web_reported = false;
    let reported_mode = permission_mode(mode).map(|(_, reported)| reported);
    let mut pending = first;
    loop {
        if cancel.is_cancelled() {
            return Outcome::Done;
        }
        let line = match pending.take() {
            Some(line) => line,
            None => {
                let next = tokio::select! {
                    () = cancel.cancelled() => return Outcome::Done,
                    next = lines.next_line() => next,
                };
                match next {
                    Ok(Some(line)) => line,
                    Ok(None) => return Outcome::Ended,
                    Err(error) => {
                        let _ = tx.send(Err(StreamError::Internal(format!(
                            "failed to read abacusai output: {error}"
                        ))));
                        return Outcome::Done;
                    }
                }
            }
        };
        match parse_line(&line) {
            Line::Init { permission_mode } => {
                // The posture rests on this mode; a program that reports another one is not used.
                if reported_mode.is_none() || permission_mode.as_deref() != reported_mode {
                    let _ = tx.send(Err(StreamError::Model(
                        "abacusai did not start in the requested permission mode".into(),
                    )));
                    return Outcome::Done;
                }
                mode_confirmed = true;
            }
            Line::Text(content) => {
                if !content.is_empty() {
                    ttft_ms.get_or_insert_with(|| start.elapsed().as_millis() as u64);
                    streamed = true;
                }
                if tx
                    .send(Ok(StreamChunk::Delta {
                        content,
                        reasoning: None,
                    }))
                    .is_err()
                {
                    return Outcome::Done;
                }
            }
            Line::Approval {
                request_id,
                tool_name,
                input,
            } => {
                // Nothing is allowed on its own: the bridge asks the person or applies the
                // posture, and a closed or failed answer is a rejection. The payload only matters
                // for the autonomy mode that is not served here. `Ungated` has no way to ask
                // (as Claude Code's `bypassPermissions`): what the program still asks about
                // there is rejected.
                let allow = if mode == AutonomyMode::Ungated {
                    false
                } else {
                    let payload = ApprovalRequestPayload::ClaudeToolCall {
                        tool_name: tool_name.clone(),
                        input: input.clone(),
                    };
                    let decision = tokio::select! {
                        () = cancel.cancelled() => return Outcome::Done,
                        decision = approval_bridge::request_approval(
                            &context.pending_tool_approvals,
                            &context.emit,
                            context.database.as_ref(),
                            &context.deny_rules,
                            thread_id,
                            AutonomyMode::Standard,
                            workspace_root,
                            tool_name,
                            input,
                            payload,
                        ) => decision,
                    };
                    matches!(decision, crate::chat::tools::ApprovalDecision::Allow)
                };
                let answer = approval_answer(&request_id, allow);
                let write = tokio::select! {
                    () = cancel.cancelled() => return Outcome::Done,
                    write = write_line(stdin, &answer) => write,
                };
                if write.is_err() {
                    return Outcome::Ended;
                }
            }
            Line::HaexTool { request_id } => {
                // haex-vault's server decides about its own tools by the agent profile and the
                // chat's approval mode and asks the person itself; the program must not ask again
                // (as Claude Code's `--allowedTools mcp__haex`), in every mode.
                let answer = approval_answer(&request_id, true);
                let write = tokio::select! {
                    () = cancel.cancelled() => return Outcome::Done,
                    write = write_line(stdin, &answer) => write,
                };
                if write.is_err() {
                    return Outcome::Ended;
                }
            }
            Line::UnknownRequest { request_id } => {
                let answer = unsupported_answer(&request_id);
                let write = tokio::select! {
                    () = cancel.cancelled() => return Outcome::Done,
                    write = write_line(stdin, &answer) => write,
                };
                if write.is_err() {
                    return Outcome::Ended;
                }
            }
            Line::Result {
                success,
                text,
                message,
                prompt_tokens,
                completion_tokens,
            } => {
                if !mode_confirmed {
                    let _ = tx.send(Err(StreamError::Model(
                        "abacusai did not confirm its permission mode".into(),
                    )));
                    return Outcome::Done;
                }
                if !success {
                    let _ = tx.send(Err(StreamError::Model(message)));
                    return Outcome::Done;
                }
                // A turn the program answered without partial events still has its text.
                if !streamed && !text.is_empty() {
                    ttft_ms.get_or_insert_with(|| start.elapsed().as_millis() as u64);
                    let _ = tx.send(Ok(StreamChunk::Delta {
                        content: text,
                        reasoning: None,
                    }));
                }
                let _ = tx.send(Ok(StreamChunk::Done {
                    finish_reason: Some("complete".to_owned()),
                    prompt_tokens,
                    completion_tokens,
                    ttft_ms,
                    total_ms: start.elapsed().as_millis() as u64,
                }));
                return Outcome::Finished;
            }
            Line::OwnWeb => {
                // Its server-side web tools cannot be blocked (spec 102 research R4): the chat
                // shows that they were used, once per start; a job start has no chat.
                if let (Some(thread), false) = (thread_id, own_web_reported) {
                    own_web_reported = true;
                    (context.emit)(
                        EVENT_OWN_WEB,
                        json!({
                            "threadId": thread,
                            "delegateKind": crate::mcp_server::delegates::kind_of(
                                DelegateVendor::Abacus
                            ),
                        }),
                    );
                }
            }
            Line::EventError(_) | Line::Other => {}
        }
    }
}
