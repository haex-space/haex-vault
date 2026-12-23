//! Starts one isolated Claude Code invocation and exposes its output as a stream.

use super::super::approval_bridge;
use super::super::autonomy::AutonomyMode;
use super::super::haex_mcp;
use super::super::process::{configure_process_group, map_spawn_error, ChildLifecycle};
use super::super::subagents;
use super::super::web_block;
use super::super::{build_transcript_prompt, DelegateChatContext, DelegateVendor};
use super::{
    abandon_start, build_command, classify_exit_error, parse_line, LineOutcome, McpArgs,
    MAX_LINES_BEFORE_INIT, MAX_STDERR_BYTES, STARTUP_PROBE_TIMEOUT,
};
use crate::adapters::types::{StreamChunk, StreamError};
use crate::adapters::{AdapterError, AdapterStream, ChatRequest};
use crate::cli_tools::runtime::DelegateRuntime;
use std::collections::VecDeque;
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Starts one isolated Claude Code invocation and exposes its output as an adapter stream.
pub(in super::super) async fn spawn_claude_invocation(
    runtime: DelegateRuntime,
    credentials: Vec<u8>,
    req: ChatRequest,
    context: DelegateChatContext,
    // The model as a subject of the agent profiles (`<provider id>:<remote id>`).
    model: String,
) -> Result<AdapterStream, AdapterError> {
    // A version that is not tested starts only where nothing has to be asked (spec 122 FR-010).
    if req.autonomy_mode != AutonomyMode::Ungated && !runtime.approvals_verified {
        return Err(super::super::approvals_unverified(DelegateVendor::Claude));
    }
    let token = super::super::decode_claude_oauth_token(&credentials)?;

    // Disposable per-invocation CLAUDE_CONFIG_DIR + cwd (spec 007-cli-delegate
    // FR-002/FR-003), inside the vault's home (spec 094 FR-011) — removed when `tmp` drops at
    // the end of the spawned task below, success or failure alike.
    let mut tmp = runtime.run_folder().map_err(|e| AdapterError::Http {
        reason: format!("failed to create the run folder for claude: {e}"),
    })?;

    let prompt = build_transcript_prompt(&req);
    // Attachment bytes go into the same disposable working directory the
    // process already runs in — Claude Code's own Read tool can then find
    // them by the filename `build_transcript_prompt` just mentioned
    // (research.md §3), with no dedicated CLI attachment flag needed.
    let mut attachment_index = 0;
    for message in &req.messages {
        for attachment in &message.attachments {
            let sandbox_name = format!(
                "attachment-{attachment_index}-{}",
                crate::passwords::binaries::sanitize_file_name(&attachment.name)
            );
            attachment_index += 1;
            tokio::fs::write(tmp.path().join(&sandbox_name), &attachment.bytes)
                .await
                .map_err(|error| AdapterError::Http {
                    reason: format!(
                        "failed to write attachment {} for claude invocation: {error}",
                        attachment.name
                    ),
                })?;
        }
    }
    let haex = haex_mcp::server_for(&context, DelegateVendor::Claude, req.thread_id, &model).await;
    let system_prompt = haex_mcp::with_instruction(
        req.system_prompt.as_deref(),
        DelegateVendor::Claude,
        haex.is_some(),
    );
    let system_prompt_path = system_prompt.as_deref().map(|system_prompt| {
        let path = tmp.path().join("system-prompt.txt");
        (path, system_prompt)
    });
    if let Some((path, system_prompt)) = &system_prompt_path {
        tokio::fs::write(path, system_prompt)
            .await
            .map_err(|error| AdapterError::Http {
                reason: format!("failed to write Claude system prompt: {error}"),
            })?;
    }
    let autonomy_mode = req.autonomy_mode;
    // `Ungated` never needs a bridge process at all — Claude is told to
    // bypass permissions entirely, so there is no approval tool call to
    // relay (tasks.md T021). haex-vault's own server comes in every mode.
    let (approve_socket, listener_task) = if autonomy_mode == AutonomyMode::Ungated {
        (None, None)
    } else {
        let socket_path = tmp.approval_socket();
        // Without Unix sockets the bind fails, and its success type is `()`.
        #[cfg_attr(not(unix), allow(clippy::let_unit_value))]
        let listener =
            approval_bridge::bind_socket(&socket_path).map_err(|error| AdapterError::Http {
                reason: format!("failed to create Claude approval socket: {error}"),
            })?;
        let listener_task = approval_bridge::start_listener(
            listener,
            context.clone(),
            req.thread_id,
            autonomy_mode,
            tmp.path().to_path_buf(),
        );
        (Some(socket_path), Some(listener_task))
    };
    let mcp_config_path =
        haex_mcp::write_claude_config(tmp.path(), approve_socket.as_deref(), haex.as_ref()).await?;
    let mut cmd = build_command(
        &runtime,
        &req.model_id,
        mcp_config_path.as_deref().map(|config| McpArgs {
            config,
            haex: haex.is_some(),
        }),
        system_prompt_path.as_ref().map(|(path, _)| path.as_path()),
        &tmp,
        autonomy_mode,
        req.reasoning_option.as_deref(),
    );
    configure_process_group(&mut cmd);
    cmd.env("CLAUDE_CODE_OAUTH_TOKEN", &token);

    let mut child = ChildLifecycle::spawn(&mut cmd, &context.children)
        .map_err(|e| map_spawn_error(DelegateVendor::Claude, e))?;

    let mut stdin = child
        .child_mut()
        .stdin
        .take()
        .ok_or_else(|| AdapterError::Http {
            reason: "failed to capture claude stdin".into(),
        })?;
    let stdout = child
        .child_mut()
        .stdout
        .take()
        .ok_or_else(|| AdapterError::Http {
            reason: "failed to capture claude stdout".into(),
        })?;
    let mut stderr = child
        .child_mut()
        .stderr
        .take()
        .ok_or_else(|| AdapterError::Http {
            reason: "failed to capture claude stderr".into(),
        })?;

    // Spawned before writing the prompt: an installed `claude` too old to
    // accept `bypassPermissions` can reject it and exit immediately, on its
    // own argument parser, before ever reading stdin — which surfaces as a
    // broken-pipe *write* failure below, not a read/EOF one. Both early-exit
    // shapes route through `classify_exit_error` so either is classified
    // the same way (tasks.md T009/T022, spec FR-013/SC-006).
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let mut chunk = [0_u8; 4096];
        loop {
            match stderr.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let remaining = MAX_STDERR_BYTES.saturating_sub(buf.len());
                    if remaining > 0 {
                        buf.extend_from_slice(&chunk[..n.min(remaining)]);
                    }
                }
            }
        }
        buf
    });

    if let Err(error) = stdin.write_all(prompt.as_bytes()).await {
        return Err(classify_exit_error(
            &mut child,
            stderr_task,
            listener_task,
            autonomy_mode,
            &format!("failed to write Claude prompt: {error}"),
        )
        .await);
    }
    if let Err(error) = stdin.shutdown().await {
        return Err(classify_exit_error(
            &mut child,
            stderr_task,
            listener_task,
            autonomy_mode,
            &format!("failed to close Claude prompt input: {error}"),
        )
        .await);
    }
    // `shutdown()` alone does not release the underlying pipe fd — only
    // `Drop` does. The success path used to return (and thus drop `stdin`)
    // almost immediately after this point, so the child always saw EOF
    // quickly; the read up to the init line below now keeps this function
    // running longer, so `stdin` must be dropped explicitly or a child that
    // actually reads its prompt from stdin (any real `claude`, and any
    // stub written to behave like one) deadlocks waiting for EOF.
    drop(stdin);

    let mut reader = BufReader::new(stdout).lines();

    // Every mode reads up to the `system`/`init` line before the stream is returned: it must show
    // the web block (spec 102 FR-007, research R1), and nothing of the answer reaches the chat
    // before. The lines before it are kept for the stream. The same read is the reactive
    // classification of spec 009 (FR-013/SC-006, tasks.md T009/T022): a slower-to-reject `claude`
    // may accept the prompt write but still exit before emitting any `stream-json` line, and
    // Claude has no separate handshake call to fail as Codex's `thread/start` does.
    let mut peeked_lines: VecDeque<String> = VecDeque::new();
    loop {
        match tokio::time::timeout(STARTUP_PROBE_TIMEOUT, reader.next_line()).await {
            Ok(Ok(Some(line))) => {
                let message = serde_json::from_str::<serde_json::Value>(&line).ok();
                let kind = |key: &str| {
                    message
                        .as_ref()
                        .and_then(|m| m.get(key))
                        .and_then(|v| v.as_str())
                        .map(str::to_owned)
                };
                let is_init = kind("type").as_deref() == Some("system")
                    && kind("subtype").as_deref() == Some("init");
                let is_result = kind("type").as_deref() == Some("result");
                peeked_lines.push_back(line);
                if is_init {
                    let checked = message
                        .as_ref()
                        .map_or(Ok(()), web_block::confirm_claude_init);
                    if let Err(reason) = checked {
                        abandon_start(&mut child, stderr_task, listener_task).await;
                        return Err(AdapterError::Unavailable { reason });
                    }
                    break;
                }
                if is_result || peeked_lines.len() >= MAX_LINES_BEFORE_INIT {
                    abandon_start(&mut child, stderr_task, listener_task).await;
                    return Err(AdapterError::Unavailable {
                        reason: web_block::refusal(
                            DelegateVendor::Claude,
                            "no init line before its answer",
                        ),
                    });
                }
            }
            Ok(Ok(None)) => {
                return Err(classify_exit_error(
                    &mut child,
                    stderr_task,
                    listener_task,
                    autonomy_mode,
                    "claude exited without producing a result",
                )
                .await);
            }
            Ok(Err(e)) => {
                abandon_start(&mut child, stderr_task, listener_task).await;
                return Err(AdapterError::Http {
                    reason: format!("failed to read claude stdout: {e}"),
                });
            }
            // A silent `claude` that neither emits output nor exits would
            // otherwise hang this probe indefinitely — cancellation aside
            // (the caller can still drop this future), nothing else here
            // bounds the wait (code review).
            Err(_) => {
                return Err(classify_exit_error(
                    &mut child,
                    stderr_task,
                    listener_task,
                    autonomy_mode,
                    &format!(
                        "claude produced no output within {STARTUP_PROBE_TIMEOUT:?} of starting"
                    ),
                )
                .await);
            }
        }
    }

    let (tx, rx) = mpsc::unbounded_channel();
    let cancellation = CancellationToken::new();
    let task_cancellation = cancellation.clone();
    let (thread_id, database) = (req.thread_id, context.database.clone());
    let join = tokio::spawn(async move {
        // Keep `tmp` alive for the whole process lifetime; it is removed
        // when this task ends, on every path below. The runtime stays as well: it holds the
        // claim on the version this run started with.
        let _tmp = tmp;
        // haex-vault's pass for this start ends with it.
        let _haex = haex;

        let start = Instant::now();
        let mut ttft_ms = None;
        let mut saw_result = false;
        let mut peeked_lines = peeked_lines;
        let mut agent_tracker = subagents::Tracker::new();
        // Spec 097 R7: the agent's own tools mark the conversation, and haex-vault's server waits
        // for this reader before it decides a write of the memory.
        let mut watch = crate::agent_memory::watch::Watch::start(thread_id, database);

        loop {
            // The lines already consumed by the read up to the init line above must be processed
            // first, before reading any further.
            let line = if let Some(line) = peeked_lines.pop_front() {
                Ok(Some(line))
            } else {
                tokio::select! {
                    _ = task_cancellation.cancelled() => {
                        child.terminate_and_reap().await;
                        stderr_task.abort();
                        let _ = stderr_task.await;
                        if let Some(task) = listener_task {
                            task.abort();
                            let _ = task.await;
                        }
                        return;
                    }
                    line = watch.next_line(&mut reader) => line,
                }
            };
            match line {
                Ok(Some(line)) => {
                    if super::super::own_tools::claude_line_is_foreign(&line) {
                        watch.saw_foreign().await;
                    }
                    match parse_line(
                        &line,
                        ttft_ms,
                        start.elapsed().as_millis() as u64,
                        &mut agent_tracker,
                    ) {
                        LineOutcome::Ignore => {}
                        LineOutcome::Chunk(chunk) => {
                            if matches!(chunk, StreamChunk::Delta { .. }) && ttft_ms.is_none() {
                                ttft_ms = Some(start.elapsed().as_millis() as u64);
                            }
                            let is_done = matches!(chunk, StreamChunk::Done { .. });
                            if is_done {
                                // The result is the regular end: the version has proven itself
                                // (spec 094 FR-022). Before the consumer sees `Done`, so what it
                                // does next finds the state settled.
                                runtime.confirm_run().await;
                            }
                            if tx.send(Ok(chunk)).is_err() {
                                // Receiver dropped (AdapterStream discarded) —
                                // stop, the caller no longer wants output.
                                child.terminate_and_reap().await;
                                stderr_task.abort();
                                let _ = stderr_task.await;
                                if let Some(task) = listener_task {
                                    task.abort();
                                    let _ = task.await;
                                }
                                return;
                            }
                            if is_done {
                                saw_result = true;
                                break;
                            }
                        }
                        LineOutcome::Error(err) => {
                            saw_result = true;
                            let _ = tx.send(Err(err));
                            break;
                        }
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    let _ = tx.send(Err(StreamError::Internal(format!(
                        "failed to read claude stdout: {e}"
                    ))));
                    break;
                }
            }
        }

        // A successful result is the end of this one-shot invocation, even
        // if a CLI keeps its server loop alive after emitting it.
        child.terminate_and_reap().await;
        let stderr_bytes = stderr_task.await.unwrap_or_default();
        if let Some(task) = listener_task {
            task.abort();
            let _ = task.await;
        }

        if !saw_result {
            let stderr_text = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
            let reason = if stderr_text.is_empty() {
                "claude exited without producing a result".to_string()
            } else {
                format!("claude exited without producing a result: {stderr_text}")
            };
            let _ = tx.send(Err(StreamError::Internal(reason)));
        }
    });

    Ok(AdapterStream::new_with_cancellation(
        rx,
        join.abort_handle(),
        cancellation,
    ))
}
