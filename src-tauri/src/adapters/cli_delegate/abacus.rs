//! The Abacus AI delegate: the vault's copy of `abacusai` driven in its JSON-lines mode, one
//! process per request (spec 096 FR-007 to FR-010, `data-model.md` §4).
//!
//! In `Standard` the program runs as `-p --input-format stream-json --output-format stream-json
//! --permission-mode supervise --settings <run>/haex-approval-settings.json`, whose ask rule `*`
//! makes every tool call, also a read-only one, a request: the host writes one `user` line, reads
//! `event` lines (the text
//! arrives as `text_delta` events), answers every other `can_use_tool` control request through
//! the approval bridge with `accept` or `reject` and nothing else (never a persistent variant),
//! and sees the turn end with a `result` line. A request for a tool of haex-vault's own server is
//! accepted without the bridge in every mode: that server checks the call against the agent
//! profile and the chat's approval mode and asks itself, as for Claude Code's
//! `--allowedTools mcp__haex`. The account's device code is an entry of the password manager; it
//! reaches the process as `CODELLM_DEVICE_CODE` after containment and never as a file or an
//! argument. `ABACUS_API_KEY` is never set.
//!
//! `Ungated` (spec 009) runs the program's own full-autonomy mode instead, as Claude Code's
//! `bypassPermissions` and Codex's `approvalPolicy: "never"` do: `--permission-mode unsupervised`
//! with a settings file without the ask rule, so no tool call asks (research §15); a request the
//! program still sends for its own tools is rejected, nothing reaches the approval bridge. In
//! both modes the settings file denies the bundled browser (spec 102); the program's server-side
//! web search and page fetch are out of reach of its rules and are only shown to the person (spec
//! 102 FR-013). `GatedPermissive` needs its own decision on what Abacus' tool names and inputs
//! mean for the deny rules (spec 096 US3), so it ends with "autonomy mode unavailable" before
//! anything starts.

use std::time::Duration;

mod command;
mod drive;
mod failures;
mod protocol;
mod run_files;
mod spawn;

pub use command::approvals_verified;
pub(super) use command::{
    build_command, permission_mode, write_run_settings, READ_ONLY_TOOLS_REACH_APPROVAL_BRIDGE,
};
#[cfg(all(test, unix))]
pub(super) use command::{chosen_model, APPROVAL_SETTINGS_FILE};
use drive::{drive, Outcome};
use failures::approvals_unverified;
pub(super) use failures::{
    credential_refused, fatal_reason, not_connected, read_stderr_tail, startup_error,
    CREDENTIAL_REFUSED,
};
#[cfg(all(test, unix))]
pub(super) use failures::{APPROVALS_UNVERIFIED, NOT_CONNECTED};
use protocol::unsupported_answer;
pub(super) use protocol::{approval_answer, parse_line, user_line, Line};
use run_files::write_attachments;
pub(super) use run_files::{read_credential, write_line};
pub(super) use spawn::spawn_abacus_invocation;
#[cfg(all(test, unix))]
use spawn::spawn_abacus_invocation_with_coverage;

/// The event that tells the chat Abacus used its own web access (spec 102 FR-013).
pub(super) const EVENT_OWN_WEB: &str = "chat-delegate-own-web";

/// The environment variable that carries the device code to the program.
pub(super) const DEVICE_CODE_ENV: &str = "CODELLM_DEVICE_CODE";

/// How long the program may take to write its first line (or to end) after it started.
const STARTUP_PROBE_TIMEOUT: Duration = Duration::from_secs(60);

#[cfg(test)]
#[path = "abacus_tests.rs"]
mod tests;
