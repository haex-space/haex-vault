//! Starts one isolated Abacus invocation and exposes its output as a stream.

use super::super::autonomy::{AutonomyMode, AutonomyUnavailable};
use super::super::process::{configure_process_group, map_spawn_error, ChildLifecycle};
use super::super::{build_transcript_prompt, haex_mcp, DelegateChatContext, DelegateVendor};
use super::{
    build_command, drive, fatal_reason, for_account, permission_mode, read_credential,
    read_stderr_tail, reason_for_account, startup_error, user_line, write_attachments, write_line,
    write_run_settings, Outcome, CREDENTIAL_REFUSED, DEVICE_CODE_ENV,
    READ_ONLY_TOOLS_REACH_APPROVAL_BRIDGE, STARTUP_PROBE_TIMEOUT,
};
use crate::adapters::types::StreamError;
use crate::adapters::{AdapterError, AdapterStream, ChatRequest};
use crate::cli_tools::runtime::DelegateRuntime;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Starts one isolated Abacus invocation and exposes its output as an adapter stream.
pub(in super::super) async fn spawn_abacus_invocation(
    runtime: DelegateRuntime,
    req: ChatRequest,
    context: DelegateChatContext,
    // The model as a subject of the agent profiles (`<provider id>:<remote id>`).
    model: String,
) -> Result<AdapterStream, AdapterError> {
    spawn_abacus_invocation_with_coverage(
        runtime,
        req,
        context,
        model,
        READ_ONLY_TOOLS_REACH_APPROVAL_BRIDGE,
    )
    .await
}

pub(super) async fn spawn_abacus_invocation_with_coverage(
    runtime: DelegateRuntime,
    req: ChatRequest,
    context: DelegateChatContext,
    model: String,
    approval_coverage_verified: bool,
) -> Result<AdapterStream, AdapterError> {
    // `GatedPermissive` is not served (see the module documentation); nothing is started for it.
    let mode = req.autonomy_mode;
    if permission_mode(mode).is_none() {
        return Err(AdapterError::Unavailable {
            reason: AutonomyUnavailable {
                vendor: DelegateVendor::Abacus,
                mode,
            }
            .to_string(),
        });
    }
    let asks = mode == AutonomyMode::Standard;
    if asks && !(approval_coverage_verified && runtime.approvals_verified) {
        return Err(super::super::approvals_unverified(DelegateVendor::Abacus));
    }
    let account = runtime.account();
    let credential = read_credential(context.database.as_ref(), account)
        .await
        .map_err(|error| for_account(error, account))?;
    let run = runtime.run_folder().map_err(|error| AdapterError::Http {
        reason: format!("failed to create the run folder for abacusai: {error}"),
    })?;
    write_attachments(&req, &run).await?;

    let haex = haex_mcp::server_for(&context, DelegateVendor::Abacus, req.thread_id, &model).await;
    let mcp_config = haex_mcp::write_claude_config(run.path(), None, haex.as_ref()).await?;
    let transcript = build_transcript_prompt(&req);
    let prompt = match haex_mcp::with_instruction(
        req.system_prompt.as_deref(),
        DelegateVendor::Abacus,
        haex.is_some(),
    ) {
        Some(system) => format!("{system}\n\n{transcript}"),
        None => transcript,
    };

    let settings = write_run_settings(&run, asks).await?;
    let mut command = build_command(
        &runtime,
        &req.model_id,
        mcp_config.as_deref(),
        &settings,
        mode,
        &run,
    );
    // After containment, on this child alone: the base layer removed every host variable of the
    // vendor first. An API key is never set.
    command.env(DEVICE_CODE_ENV, credential.secret());
    drop(credential);
    configure_process_group(&mut command);
    let mut child = ChildLifecycle::spawn(&mut command, &context.children)
        .map_err(|error| map_spawn_error(DelegateVendor::Abacus, error))?;
    let mut stdin = child
        .child_mut()
        .stdin
        .take()
        .ok_or_else(|| AdapterError::Http {
            reason: "failed to capture abacusai stdin".into(),
        })?;
    let stdout = child
        .child_mut()
        .stdout
        .take()
        .ok_or_else(|| AdapterError::Http {
            reason: "failed to capture abacusai stdout".into(),
        })?;
    let stderr = child
        .child_mut()
        .stderr
        .take()
        .ok_or_else(|| AdapterError::Http {
            reason: "failed to capture abacusai stderr".into(),
        })?;
    let stderr_task = tokio::spawn(read_stderr_tail(stderr));
    let mut lines = BufReader::new(stdout).lines();

    // A program that ends at once (a refused credential, a bad installation) is classified from
    // what it said on stderr, before any stream is returned.
    let first = tokio::time::timeout(STARTUP_PROBE_TIMEOUT, async {
        write_line(&mut stdin, &user_line(&prompt)).await?;
        lines.next_line().await
    })
    .await;
    let first = match first {
        Ok(Ok(Some(line))) => Some(line),
        Ok(Ok(None) | Err(_)) => {
            child.terminate_and_reap().await;
            let stderr = stderr_task.await.unwrap_or_default();
            return Err(for_account(startup_error(&stderr), account));
        }
        Err(_) => {
            child.terminate_and_reap().await;
            stderr_task.abort();
            let _ = stderr_task.await;
            return Err(AdapterError::Http {
                reason: "abacusai did not start in time".into(),
            });
        }
    };

    let (tx, rx) = mpsc::unbounded_channel();
    let cancellation = CancellationToken::new();
    let task_cancellation = cancellation.clone();
    let thread_id = req.thread_id;
    let workspace_root = run.path().to_path_buf();
    let join = tokio::spawn(async move {
        // The run folder and haex-vault's pass end with this start.
        let _run = run;
        let _haex = haex;
        let outcome = drive(
            &mut stdin,
            &mut lines,
            first,
            &tx,
            &task_cancellation,
            &context,
            thread_id,
            &workspace_root,
            mode,
        )
        .await;
        // The turn is over: closing stdin lets the program end by itself; the process group is
        // ended in any case.
        drop(stdin);
        if matches!(outcome, Outcome::Finished) {
            runtime.confirm_run().await;
        }
        child.terminate_and_reap().await;
        if matches!(outcome, Outcome::Ended) {
            // The program ended without a result: its last words explain why.
            let stderr = stderr_task.await.unwrap_or_default();
            let reason = fatal_reason(&String::from_utf8_lossy(&stderr));
            let _ = tx.send(Err(match reason.as_deref() {
                Some("not_authenticated" | "access_denied") => {
                    StreamError::Model(reason_for_account(CREDENTIAL_REFUSED, account))
                }
                Some(reason) => StreamError::Internal(format!("abacusai: {reason}")),
                None => StreamError::UnexpectedEnd,
            }));
        } else {
            stderr_task.abort();
            let _ = stderr_task.await;
        }
    });

    Ok(AdapterStream::new_with_cancellation(
        rx,
        join.abort_handle(),
        cancellation,
    ))
}
