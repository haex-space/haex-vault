//! Starts one isolated Codex app-server session and exposes its output as a stream.

use super::super::autonomy::{self, AutonomyMode};
use super::super::codex_auth::{AuthFolder, CredentialStore};
use super::super::haex_mcp;
use super::super::process::{configure_process_group, map_spawn_error, ChildLifecycle};
use super::super::web_block;
use super::super::{build_transcript_prompt, DelegateChatContext, DelegateVendor};
use super::{
    build_command, call_with_timeout, categorize_line, chosen_model, read_limited,
    respond_to_server_request, turn_completed_failure, wait_for_haex_server, with_stderr,
    HaexStartup, Line, CLIENT_NAME, CLIENT_VERSION, MAX_FEATURE_PAGES, STDERR_DRAIN_TIMEOUT,
};
use crate::adapters::types::{StreamChunk, StreamError};
use crate::adapters::{AdapterError, AdapterStream, ChatRequest};
use crate::cli_tools::runtime::DelegateRuntime;
use base64::Engine;
use serde_json::{json, Value};
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Starts one isolated Codex app-server session and exposes its output as an adapter stream.
pub(in super::super) async fn spawn_codex_app_server(
    runtime: DelegateRuntime,
    credentials: Vec<u8>,
    req: ChatRequest,
    context: DelegateChatContext,
    // The model as a subject of the agent profiles (`<provider id>:<remote id>`).
    model: String,
    store: Option<CredentialStore>,
) -> Result<AdapterStream, AdapterError> {
    // A version that is not tested starts only where nothing has to be asked (spec 122 FR-010).
    if req.autonomy_mode != AutonomyMode::Ungated && !runtime.approvals_verified {
        return Err(super::super::approvals_unverified(DelegateVendor::Codex));
    }
    let run = runtime.run_folder().map_err(|error| AdapterError::Http {
        reason: format!("failed to create the run folder for codex: {error}"),
    })?;
    // Reads a refreshed token back when it is dropped, however this run ends. Declared before the
    // child, so the program is gone by then.
    let tmp = AuthFolder::create(run, credentials, store).await?;

    // haex-vault's own server for a registered delegate (spec 021 R7).
    let haex = haex_mcp::server_for(&context, DelegateVendor::Codex, req.thread_id, &model).await;
    haex_mcp::write_codex_config(tmp.run().path(), haex.as_ref()).await?;

    let mut command = build_command(&runtime, tmp.run());
    configure_process_group(&mut command);
    let mut child = ChildLifecycle::spawn(&mut command, &context.children)
        .map_err(|error| map_spawn_error(DelegateVendor::Codex, error))?;
    let mut stdin = child
        .child_mut()
        .stdin
        .take()
        .ok_or_else(|| AdapterError::Http {
            reason: "failed to capture codex stdin".into(),
        })?;
    let stdout = child
        .child_mut()
        .stdout
        .take()
        .ok_or_else(|| AdapterError::Http {
            reason: "failed to capture codex stdout".into(),
        })?;
    let stderr = child
        .child_mut()
        .stderr
        .take()
        .ok_or_else(|| AdapterError::Http {
            reason: "failed to capture codex stderr".into(),
        })?;
    let mut stderr_task = tokio::spawn(read_limited(stderr));
    let mut lines = BufReader::new(stdout).lines();
    let mut next_id = 1_i64;
    let mut startup = HaexStartup::default();
    let original_thread_id = req.thread_id;
    let autonomy_mode = req.autonomy_mode;
    let workspace_root = tmp.run().path().to_path_buf();

    let handshake = async {
        call_with_timeout(
            &mut stdin,
            &mut lines,
            &mut next_id,
            &mut startup,
            "initialize",
            json!({"clientInfo": {"name": CLIENT_NAME, "version": CLIENT_VERSION}}),
            &context,
            original_thread_id,
            autonomy_mode,
            &workspace_root,
        )
        .await?;
        // Before any thread: the program must report its web block (spec 102 FR-007, research R2).
        let config_read = call_with_timeout(
            &mut stdin,
            &mut lines,
            &mut next_id,
            &mut startup,
            "config/read",
            json!({"includeLayers": false}),
            &context,
            original_thread_id,
            autonomy_mode,
            &workspace_root,
        )
        .await?;
        let mut features = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_FEATURE_PAGES {
            let mut params = json!({});
            if let Some(cursor) = &cursor {
                params["cursor"] = json!(cursor);
            }
            let page = call_with_timeout(
                &mut stdin,
                &mut lines,
                &mut next_id,
                &mut startup,
                "experimentalFeature/list",
                params,
                &context,
                original_thread_id,
                autonomy_mode,
                &workspace_root,
            )
            .await?;
            features.extend(page["data"].as_array().cloned().unwrap_or_default());
            cursor = page["nextCursor"].as_str().map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        web_block::confirm_codex(&config_read, &features)
            .map_err(|reason| AdapterError::Unavailable { reason })?;
        // `Ungated` sets the delegate's own native full-autonomy mechanism
        // (research.md §2): `approvalPolicy: "never"` means Codex never
        // emits an approval callback at all, and `sandbox` is made
        // explicit rather than left to Codex's default so a future
        // upstream default change cannot silently widen `ungated` further.
        // `Standard`/`GatedPermissive` keep today's exact params — only
        // the approval *decision function* changes for `GatedPermissive`
        // (approval_bridge.rs), not what Codex asks approval for.
        let mut thread_start_params = json!({
            "cwd": tmp.run().path().to_string_lossy(),
            "approvalPolicy": "on-request",
            "approvalsReviewer": "user",
            // Codex's equivalent of Claude's `--append-system-prompt-file`
            // (spec.md FR-010) — haex-vault passes context explicitly rather
            // than relying on file-based discovery.
            "developerInstructions": haex_mcp::with_instruction(
                req.system_prompt.as_deref(),
                DelegateVendor::Codex,
                haex.is_some(),
            ),
        });
        if autonomy_mode == AutonomyMode::Ungated {
            thread_start_params["approvalPolicy"] = json!("never");
            thread_start_params["sandbox"] = json!("workspace-write");
        }
        // The model the user picked from the list the account offers (`codex_models`). A chat
        // from before the list carries the vendor's placeholder id, which names no model: Codex
        // then runs its own default.
        if let Some(model_id) = chosen_model(&req.model_id) {
            thread_start_params["model"] = json!(model_id);
        }
        let thread_result = call_with_timeout(
            &mut stdin,
            &mut lines,
            &mut next_id,
            &mut startup,
            "thread/start",
            thread_start_params,
            &context,
            original_thread_id,
            autonomy_mode,
            &workspace_root,
        )
        .await?;
        let codex_thread_id = thread_result
            .get("thread")
            .and_then(|thread| thread.get("id"))
            .and_then(Value::as_str)
            .ok_or_else(|| AdapterError::Http {
                reason: "codex thread/start response missing thread.id".into(),
            })?
            .to_string();
        let prompt = build_transcript_prompt(&req);
        let mut input = vec![json!({"type": "text", "text": prompt})];
        for attachment in req
            .messages
            .iter()
            .flat_map(|message| message.attachments.iter())
            .filter(|attachment| attachment.kind == crate::adapters::types::AttachmentKind::Image)
        {
            let data = base64::engine::general_purpose::STANDARD.encode(&attachment.bytes);
            input.push(json!({
                "type": "image",
                "url": format!("data:{};base64,{data}", attachment.media_type),
            }));
        }
        let mut turn_params = json!({
            "threadId": codex_thread_id,
            "input": input,
        });
        // The reasoning effort `send_message` validated against the options of this model.
        if let Some(effort) = req.reasoning_option.as_deref() {
            turn_params["effort"] = json!(effort);
        }
        // The turn lists the tools of the session as it begins: with HaexVault's server still
        // starting it would begin without them.
        if haex.is_some() {
            wait_for_haex_server(
                &mut stdin,
                &mut lines,
                &mut startup,
                &context,
                original_thread_id,
                autonomy_mode,
                &workspace_root,
            )
            .await?;
        }
        call_with_timeout(
            &mut stdin,
            &mut lines,
            &mut next_id,
            &mut startup,
            "turn/start",
            turn_params,
            &context,
            original_thread_id,
            autonomy_mode,
            &workspace_root,
        )
        .await
    };
    if let Err(error) = handshake.await {
        child.terminate_and_reap().await;
        // The child is gone, so its stderr ends: a program that refused a switch at start
        // (`Unknown feature flag`, spec 102 FR-007) says so there.
        let stderr = match tokio::time::timeout(STDERR_DRAIN_TIMEOUT, &mut stderr_task).await {
            Ok(read) => read.unwrap_or_default(),
            Err(_) => {
                stderr_task.abort();
                Vec::new()
            }
        };
        let error = with_stderr(error, &String::from_utf8_lossy(&stderr));
        // Reactive classification (spec FR-013/SC-006, tasks.md T009/T022):
        // an installed `codex` too old to accept `approvalPolicy`/`sandbox`
        // rejects `thread/start` with a JSON-RPC error, which surfaces here
        // synchronously — before any stream is returned — unlike Claude's
        // equivalent case (see the peek-ahead below).
        if autonomy_mode != AutonomyMode::Standard {
            if let Some(unavailable) = autonomy::classify_autonomy_spawn_error(
                DelegateVendor::Codex,
                autonomy_mode,
                &error.to_string(),
            ) {
                return Err(AdapterError::Unavailable {
                    reason: unavailable.to_string(),
                });
            }
        }
        return Err(error);
    }

    let (tx, rx) = mpsc::unbounded_channel();
    let cancellation = CancellationToken::new();
    let task_cancellation = cancellation.clone();
    let join = tokio::spawn(async move {
        let _tmp = tmp;
        // haex-vault's pass for this start ends with it.
        let _haex = haex;
        let start = Instant::now();
        let mut ttft_ms = None;
        let mut last_usage: Option<(Option<usize>, Option<usize>)> = None;
        // Spec 097 R7 and the Codex spike: the items of Codex's own tools mark the conversation,
        // and haex-vault's server waits for this reader before it decides a write of the memory.
        let mut watch =
            crate::agent_memory::watch::Watch::start(original_thread_id, context.database.clone());
        loop {
            let line = tokio::select! {
                _ = task_cancellation.cancelled() => {
                    child.terminate_and_reap().await;
                    stderr_task.abort();
                    let _ = stderr_task.await;
                    return;
                }
                line = watch.next_line(&mut lines) => {
                    line.map(|line| categorize_line(line.as_deref()))
                }
            };
            if let Ok(Line::Notification { method, params }) = &line {
                if super::super::own_tools::codex_item_is_foreign(method, params) {
                    watch.saw_foreign().await;
                }
            }
            match line {
                Ok(Line::ServerRequest { id, method, params }) => {
                    let _ = respond_to_server_request(
                        &mut stdin,
                        id,
                        &method,
                        params,
                        &context,
                        original_thread_id,
                        autonomy_mode,
                        &workspace_root,
                    )
                    .await;
                }
                Ok(Line::Notification { method, params }) => match method.as_str() {
                    "item/agentMessage/delta" => {
                        let Some(delta) = params.get("delta").and_then(Value::as_str) else {
                            continue;
                        };
                        if ttft_ms.is_none() {
                            ttft_ms = Some(start.elapsed().as_millis() as u64);
                        }
                        if tx
                            .send(Ok(StreamChunk::Delta {
                                content: delta.to_string(),
                                reasoning: None,
                            }))
                            .is_err()
                        {
                            child.terminate_and_reap().await;
                            stderr_task.abort();
                            let _ = stderr_task.await;
                            return;
                        }
                    }
                    "thread/tokenUsage/updated" => {
                        let usage = params.get("tokenUsage").and_then(|value| value.get("last"));
                        last_usage = Some((
                            usage
                                .and_then(|value| value.get("inputTokens"))
                                .and_then(Value::as_u64)
                                .map(|value| value as usize),
                            usage
                                .and_then(|value| value.get("outputTokens"))
                                .and_then(Value::as_u64)
                                .map(|value| value as usize),
                        ));
                    }
                    "turn/completed" => {
                        if let Some(message) = turn_completed_failure(&params) {
                            let _ = tx.send(Err(StreamError::Model(message)));
                            break;
                        }
                        let (prompt_tokens, completion_tokens) = last_usage.unwrap_or((None, None));
                        // Only a completed turn is the regular end: an interrupted turn has not
                        // proven the version (spec 094 FR-022).
                        if params
                            .get("turn")
                            .and_then(|turn| turn.get("status"))
                            .and_then(Value::as_str)
                            == Some("completed")
                        {
                            runtime.confirm_run().await;
                        }
                        let _ = tx.send(Ok(StreamChunk::Done {
                            finish_reason: Some("complete".to_string()),
                            prompt_tokens,
                            completion_tokens,
                            ttft_ms,
                            total_ms: start.elapsed().as_millis() as u64,
                        }));
                        break;
                    }
                    "turn/failed" => {
                        let message = params
                            .get("error")
                            .and_then(Value::as_str)
                            .unwrap_or("codex turn failed")
                            .to_string();
                        let _ = tx.send(Err(StreamError::Model(message)));
                        break;
                    }
                    _ => {}
                },
                Ok(Line::Eof) => {
                    let _ = tx.send(Err(StreamError::UnexpectedEnd));
                    break;
                }
                Ok(_) => {}
                Err(error) => {
                    let _ = tx.send(Err(StreamError::Internal(format!(
                        "failed to read codex stdout: {error}"
                    ))));
                    break;
                }
            }
        }
        // `app-server` is persistent by design; a completed turn does not
        // imply that the process exits. End this one-shot adapter stream by
        // terminating and reaping the whole process group before draining
        // the bounded stderr task.
        child.terminate_and_reap().await;
        let _stderr_bytes = stderr_task.await.unwrap_or_default();
    });

    Ok(AdapterStream::new_with_cancellation(
        rx,
        join.abort_handle(),
        cancellation,
    ))
}
