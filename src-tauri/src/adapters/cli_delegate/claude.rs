//! `claude -p` process driver (tasks.md T013, T015). Drives one
//! `stream_chat` call to completion as a subprocess and translates its
//! `--output-format stream-json` events into [`StreamChunk`](crate::adapters::types::StreamChunk)s.
//!
//! The command uses an isolated configuration directory and routes Claude's
//! live permission-prompt tool through the shared haex-vault approval bridge.
//!
//! Deliberately over the repo's 500-LoC soft threshold: parsing the
//! stream-json line protocol, building the `claude` invocation, and
//! classifying its exit failures are one cohesive "drive this subprocess
//! call" responsibility with a single change reason (the `claude -p`
//! contract), and splitting them across files would scatter one thing
//! readers need to see together. When the parser gains another event family,
//! extract the stream-json parser into `claude_protocol.rs` and leave process
//! setup/shutdown in this module.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::cli_tools::runtime::{DelegateRuntime, RunFolder};

use super::autonomy::AutonomyMode;
use super::haex_mcp;
use super::web_block;
use super::DelegateVendor;

mod exit;
mod parse;
mod spawn;

use exit::{abandon_start, classify_exit_error};
pub(super) use parse::{parse_line, LineOutcome};
pub(super) use spawn::spawn_claude_invocation;

/// Caps how much of a `claude` stderr we keep around for an error
/// message — mirrors `chat/tools/cli.rs`'s own output cap, just applied
/// to diagnostics rather than command output.
const MAX_STDERR_BYTES: usize = 64 * 1024;

/// Bounds the `Ungated` "first line vs. early exit" startup probe (see its
/// call site below) — mirrors `codex.rs`'s `HANDSHAKE_TIMEOUT` for the
/// analogous wait on Codex's own startup handshake.
const STARTUP_PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// How many lines may come before the `system`/`init` line (hook and status lines) before the
/// start counts as one without it (spec 102 FR-007).
const MAX_LINES_BEFORE_INIT: usize = 64;

/// The `--mcp-config` file and whether it carries haex-vault's own server.
pub(super) struct McpArgs<'a> {
    pub config: &'a Path,
    pub haex: bool,
}

pub(super) fn build_command(
    runtime: &DelegateRuntime,
    model: &str,
    mcp: Option<McpArgs<'_>>,
    system_prompt_path: Option<&Path>,
    run: &RunFolder,
    autonomy_mode: AutonomyMode,
    reasoning_option: Option<&str>,
) -> Command {
    // The vault's own installation, never a name looked up on the host (spec 094 FR-003).
    let mut cmd = Command::new(&runtime.executable);
    cmd.args(&runtime.vendor.config_args);
    // Its own web tools and "Claude in Chrome" off in every mode (spec 102, research R1).
    cmd.args(web_block::claude_args());
    cmd.arg("-p")
        .arg("--output-format")
        .arg("stream-json")
        .arg("--verbose")
        .arg("--include-partial-messages");
    // `req.model_id` is a real Anthropic model id from `fetch_claude_models`
    // (mod.rs) — `claude --help` documents `--model` as accepting either a
    // short alias or "a model's full name", and the id the models API
    // returns satisfies the latter. An empty id (e.g. a session loaded
    // before this feature existed) falls back to the CLI's own default
    // rather than passing `--model ""`. The vendor discriminator
    // (`DelegateVendor::Claude.as_str()`) is the same fallback: it's the
    // synthetic single-model id `list_models` returned for Claude before
    // this change, still persisted as a thread's `last_model_id` for
    // anyone who connected before the real model list existed, and isn't
    // a real alias `claude` itself accepts.
    if !model.is_empty() && model != DelegateVendor::Claude.as_str() {
        cmd.arg("--model").arg(model);
    }
    // Real Claude Code CLI flag, passed through as the option id
    // `send_message` already validated against this model's cached options.
    if let Some(level) = reasoning_option {
        cmd.arg("--effort").arg(level);
    }
    if autonomy_mode == AutonomyMode::Ungated {
        // Native full-autonomy mechanism (research.md §2): no bridge is
        // spawned for this mode at all, so there is no approval tool to
        // wire up either. `Standard`/`GatedPermissive` keep today's exact
        // command — only the approval *decision function* changes for
        // `GatedPermissive` (approval_bridge.rs), not the invocation.
        cmd.arg("--permission-mode").arg("bypassPermissions");
    } else {
        cmd.arg("--permission-mode")
            .arg("default")
            .arg("--permission-prompt-tool")
            .arg("mcp__haex-approve__approve");
    }
    // The approval bridge outside `Ungated`, and haex-vault's own server for a registered delegate in
    // every mode (spec 021 R7).
    if let Some(mcp) = mcp {
        cmd.arg("--mcp-config").arg(mcp.config);
        // haex-vault asks for its own tools by the delegate's approval mode; Claude must not ask again.
        if mcp.haex {
            cmd.arg("--allowedTools").arg(haex_mcp::CLAUDE_HAEX_TOOLS);
        }
    }
    if let Some(system_prompt_path) = system_prompt_path {
        cmd.arg("--append-system-prompt-file")
            .arg(system_prompt_path);
    }
    cmd.current_dir(run.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // The home, the temp folders, `CLAUDE_CONFIG_DIR` and the tool's update switch: all inside the
    // vault, all on this child alone (spec 094 FR-011).
    runtime.contain(cmd.as_std_mut(), run);
    cmd
}
