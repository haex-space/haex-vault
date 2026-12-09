//! `codex app-server --stdio` process driver.

use std::process::Stdio;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::process::Command;

use crate::cli_tools::runtime::{DelegateRuntime, RunFolder};

use super::web_block;

mod approvals;
mod calls;
mod protocol;
mod spawn;
mod startup;

#[cfg(test)]
pub(super) use approvals::build_codex_payload;
use approvals::respond_to_server_request;
use calls::call_with_timeout;
pub(super) use calls::{read_limited, with_stderr};
pub(super) use protocol::{
    build_request, categorize_line, read_line, turn_completed_failure, write_message, Line,
};
pub(super) use spawn::spawn_codex_app_server;
use startup::wait_for_haex_server;
pub(super) use startup::{haex_startup_of, HaexStartup};

const CLIENT_NAME: &str = "haex";
const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the stderr of a failed start is still read after the program ended.
const STDERR_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
/// How many pages of `experimentalFeature/list` are read at most; 0.169.0 answers in one.
const MAX_FEATURE_PAGES: usize = 16;
pub(super) const MAX_STDERR_BYTES: usize = 64 * 1024;

/// The vault's own installation, with the switches the vendor always gets (no update check, no
/// plugin catalog clone through the host's `git`) before the subcommand, and contained to the
/// vault (spec 094 FR-003, FR-011).
pub(super) fn build_command(runtime: &DelegateRuntime, run: &RunFolder) -> Command {
    let mut cmd = Command::new(&runtime.executable);
    cmd.args(&runtime.vendor.config_args);
    // Its own web search and browser features off in every mode (spec 102, research R2).
    cmd.args(web_block::codex_args());
    cmd.arg("app-server").arg("--stdio");
    cmd.current_dir(run.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    runtime.contain(cmd.as_std_mut(), run);
    cmd
}

/// The model id to hand to Codex, or none when the request names no real model (empty, or the
/// vendor's placeholder id of the time before models were listed).
pub(super) fn chosen_model(model_id: &str) -> Option<&str> {
    let model_id = model_id.trim();
    (!model_id.is_empty() && model_id != super::codex_models::LEGACY_MODEL_ID).then_some(model_id)
}

/// The answer to a question of an MCP server that haex-vault does not answer for.
pub(super) fn elicitation_decline() -> Value {
    json!({"action": "decline"})
}
