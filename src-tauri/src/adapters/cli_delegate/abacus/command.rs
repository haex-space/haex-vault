//! How an Abacus request becomes a program invocation: the permission mode, the run's approval settings, the release gate, the model choice and the command line.

use super::super::autonomy::AutonomyMode;
use super::super::{web_block, DelegateVendor};
use crate::adapters::AdapterError;
use crate::cli_tools::runtime::{DelegateRuntime, RunFolder};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Stdio;
use tokio::process::Command;

/// The `--permission-mode` an autonomy mode starts the program in, and the name the program reports
/// for it in its `init` message (measured with 2.10.23, research §15: `supervise` reports
/// `DEFAULT`, `unsupervised` reports `YOLO`). `None` for a mode that is not served.
pub(in super::super) fn permission_mode(
    mode: AutonomyMode,
) -> Option<(&'static str, &'static str)> {
    match mode {
        AutonomyMode::Standard => Some(("supervise", "DEFAULT")),
        AutonomyMode::Ungated => Some(("unsupervised", "YOLO")),
        AutonomyMode::GatedPermissive => None,
    }
}

/// The settings file every run hands the program (`--settings`), in the run folder, in every
/// served mode. Measured (research §12): in `supervise` the program runs read-only tools (`read`,
/// also outside the working folder, and `bash ls`) without a `can_use_tool` request; with the ask
/// rule `*` every tool call reaches the approval bridge, also when a config in the vault home asks
/// for `YOLO` and allows everything. Its deny rules block the bundled browser in both modes
/// (spec 102 research R4); deny is judged before ask and before the YOLO auto-allow.
pub(in super::super) const APPROVAL_SETTINGS_FILE: &str = "haex-approval-settings.json";

/// The content of [`APPROVAL_SETTINGS_FILE`]: the web block's deny rules always, and the ask rule
/// `*` when every tool call asks (`Standard`).
pub(in super::super) fn run_settings(asks: bool) -> Value {
    let mut permissions = json!({ "deny": web_block::ABACUS_DENY_RULES });
    if asks {
        permissions["ask"] = json!(["*"]);
    }
    json!({ "permissions": permissions })
}

/// Writes [`run_settings`] into the run folder and returns its path.
pub(in super::super) async fn write_run_settings(
    run: &RunFolder,
    asks: bool,
) -> Result<std::path::PathBuf, AdapterError> {
    let settings = run.path().join(APPROVAL_SETTINGS_FILE);
    tokio::fs::write(&settings, run_settings(asks).to_string())
        .await
        .map_err(|error| AdapterError::Http {
            reason: format!("failed to write the run settings for abacusai: {error}"),
        })?;
    Ok(settings)
}

/// The release gate of spec 096 T034. Open since T035 recorded (research §12, 2026-11-24) that
/// with the ask rule of [`APPROVAL_SETTINGS_FILE`] read-only and changing tools both reach the
/// approval bridge, also against a home config that allows every tool.
pub(in super::super) const READ_ONLY_TOOLS_REACH_APPROVAL_BRIDGE: bool = true;

/// Whether the gate lets requests through; the model picker and Settings ask the backend for it
/// (`cli_delegate_unverified_approvals`), so the flag has one home.
pub fn approvals_verified() -> bool {
    READ_ONLY_TOOLS_REACH_APPROVAL_BRIDGE
}

/// The model id to hand to the program, or none when the request names the account default (the
/// vendor id, or an empty id).
pub(in super::super) fn chosen_model(model_id: &str) -> Option<&str> {
    let model_id = model_id.trim();
    (!model_id.is_empty() && model_id != DelegateVendor::Abacus.as_str()).then_some(model_id)
}

/// The vault's own installation started in its JSON-lines mode, contained to the vault, in the
/// permission mode of `mode` (a served one) with `settings` (the file of [`run_settings`]). The
/// device code is not set here: it is set on the child after containment, in
/// [`spawn_abacus_invocation`].
pub(in super::super) fn build_command(
    runtime: &DelegateRuntime,
    model_id: &str,
    mcp_config: Option<&Path>,
    settings: &Path,
    mode: AutonomyMode,
    run: &RunFolder,
) -> Command {
    let (flag, _) = permission_mode(mode).expect("a served mode");
    let mut cmd = Command::new(&runtime.executable);
    cmd.args(&runtime.vendor.config_args);
    cmd.arg("-p")
        .arg("--input-format")
        .arg("stream-json")
        .arg("--output-format")
        .arg("stream-json")
        .arg("--include-partial-messages")
        .arg("--permission-mode")
        .arg(flag)
        .arg("--no-agents-md");
    if let Some(model) = chosen_model(model_id) {
        cmd.arg("--model").arg(model);
    }
    if let Some(config) = mcp_config {
        cmd.arg("--mcp-config").arg(config);
    }
    cmd.arg("--settings").arg(settings);
    cmd.current_dir(run.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    runtime.contain(cmd.as_std_mut(), run);
    cmd
}
