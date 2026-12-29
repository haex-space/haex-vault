//! Unit tests for `codex.rs`'s JSON-RPC line classifier and request
//! builder (tasks.md T012). Event shapes are the real ones captured
//! live in research.md §2, not invented fixtures.

use serde_json::json;

use super::autonomy::{ApprovalRequestPayload, AutonomyMode};
use super::codex::{
    build_codex_payload, build_command, build_request, categorize_line, haex_startup_of,
    spawn_codex_app_server, turn_completed_failure, with_stderr, HaexStartup, Line,
};
use super::DelegateChatContext;
use crate::adapters::{AdapterError, ChatRequest};
use crate::cli_tools::runtime::DelegateRuntime;

/// Spec 094 FR-003, FR-011: the vault's own program by its path, the vendor's switches before the
/// subcommand, and the child contained to the vault.
#[test]
fn the_command_runs_the_installed_program_with_the_vendors_switches_in_the_vault() {
    let dir = tempfile::TempDir::new().unwrap();
    let runtime = DelegateRuntime::for_stub("codex", dir.path().join("stub-codex"), dir.path());
    let run = runtime.run_folder().unwrap();
    let cmd = build_command(&runtime, &run);
    let std_cmd = cmd.as_std();

    assert_eq!(std_cmd.get_program(), dir.path().join("stub-codex"));
    let args: Vec<String> = std_cmd
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let subcommand = args.iter().position(|a| a == "app-server").unwrap();
    assert_eq!(args[subcommand + 1], "--stdio");
    // No update check and no plugin catalog clone (which would need the host's `git`).
    assert_eq!(&args[..2], ["-c", "check_for_update_on_startup=false"]);
    assert!(args[..subcommand]
        .windows(2)
        .any(|w| w == ["--disable", "plugins"]));
    assert_eq!(std_cmd.get_current_dir(), Some(run.path()));
    let codex_home = std_cmd
        .get_envs()
        .find(|(k, _)| *k == "CODEX_HOME")
        .and_then(|(_, v)| v);
    assert_eq!(codex_home, Some(run.path().as_os_str()));
}

/// Codex reads the answer to `mcpServer/elicitation/request` by its `action`; the `decision` of
/// the command and file approvals is no answer to it (schema of codex 0.169.0).
#[test]
fn a_question_of_an_mcp_server_is_declined_in_its_own_shape() {
    let answer = super::codex::elicitation_decline();
    assert_eq!(answer, json!({"action": "decline"}));
    assert!(answer.get("decision").is_none());
}

#[test]
fn build_request_matches_the_client_request_envelope() {
    let value = build_request(3, "turn/start", json!({"threadId": "abc"}));
    assert_eq!(value["jsonrpc"], "2.0");
    assert_eq!(value["id"], 3);
    assert_eq!(value["method"], "turn/start");
    assert_eq!(value["params"]["threadId"], "abc");
}

#[test]
fn a_response_to_our_own_request_is_recognized() {
    let line = r#"{"id": 2, "result": {"thread": {"id": "01a0"}}}"#;
    match categorize_line(Some(line)) {
        Line::Response { id, value } => {
            assert_eq!(id, 2);
            assert_eq!(value["result"]["thread"]["id"], "01a0");
        }
        other => panic!("expected Response, got {other:?}"),
    }
}

#[test]
fn a_live_approval_request_is_recognized_as_a_server_request() {
    // Verbatim shape from the research.md §2 live spike.
    let line = r#"{"method": "item/commandExecution/requestApproval", "id": 0, "params": {"threadId": "t", "turnId": "u", "itemId": "exec-1", "startedAtMs": 1, "command": "touch x"}}"#;
    match categorize_line(Some(line)) {
        Line::ServerRequest { id, method, .. } => {
            assert_eq!(id, json!(0));
            assert_eq!(method, "item/commandExecution/requestApproval");
        }
        other => panic!("expected ServerRequest, got {other:?}"),
    }
}

#[test]
fn a_notification_has_no_id() {
    let line = r#"{"method": "turn/completed", "params": {"threadId": "t"}}"#;
    match categorize_line(Some(line)) {
        Line::Notification { method, .. } => assert_eq!(method, "turn/completed"),
        other => panic!("expected Notification, got {other:?}"),
    }
}

#[test]
fn turn_completed_with_status_failed_reports_the_error_message() {
    // Verbatim shape observed live from a genuine auth failure (garbage
    // credential in an isolated CODEX_HOME, research.md §6) -- codex has
    // no separate `turn/failed` notification for this case, only
    // `turn.status` inside `turn/completed` distinguishes it.
    let params = json!({
        "threadId": "t",
        "turn": {
            "id": "u",
            "status": "failed",
            "error": {"message": "unexpected status 401 Unauthorized: Missing bearer or basic authentication in header"}
        }
    });
    assert_eq!(
        turn_completed_failure(&params).as_deref(),
        Some(
            "unexpected status 401 Unauthorized: Missing bearer or basic authentication in header"
        )
    );
}

#[test]
fn turn_completed_with_status_completed_reports_no_failure() {
    let params = json!({
        "threadId": "t",
        "turn": {"id": "u", "status": "completed", "error": null, "items": []}
    });
    assert_eq!(turn_completed_failure(&params), None);
}

#[test]
fn turn_completed_failed_without_an_error_message_still_reports_a_failure() {
    let params = json!({"turn": {"id": "u", "status": "failed"}});
    assert_eq!(
        turn_completed_failure(&params).as_deref(),
        Some("codex turn failed")
    );
}

#[test]
fn eof_and_blank_and_malformed_lines_do_not_panic() {
    assert!(matches!(categorize_line(None), Line::Eof));
    assert!(matches!(categorize_line(Some("")), Line::Unrecognized));
    assert!(matches!(
        categorize_line(Some("not json")),
        Line::Unrecognized
    ));
}

// --- build_codex_payload fail-closed cases (code review) ---

#[test]
fn command_execution_payload_carries_command_and_cwd() {
    let params = json!({"command": "ls -la", "cwd": "/workspace"});
    match build_codex_payload("item/commandExecution/requestApproval", &params) {
        ApprovalRequestPayload::CodexCommandExecution { command, cwd, .. } => {
            assert_eq!(command, "ls -la");
            assert_eq!(cwd.as_deref(), Some("/workspace"));
        }
        other => panic!("expected CodexCommandExecution, got {other:?}"),
    }
}

#[test]
fn file_change_payload_has_no_fields() {
    assert_eq!(
        build_codex_payload("item/fileChange/requestApproval", &json!({})),
        ApprovalRequestPayload::CodexFileChange
    );
}

#[test]
fn command_execution_missing_command_is_unevaluable_not_empty() {
    let params = json!({"cwd": "/workspace"});
    assert_eq!(
        build_codex_payload("item/commandExecution/requestApproval", &params),
        ApprovalRequestPayload::CodexUnevaluable
    );
}

#[test]
fn command_execution_missing_cwd_is_unevaluable_not_empty() {
    let params = json!({"command": "ls -la"});
    assert_eq!(
        build_codex_payload("item/commandExecution/requestApproval", &params),
        ApprovalRequestPayload::CodexUnevaluable
    );
}

#[test]
fn command_execution_null_cwd_is_unevaluable_not_none() {
    // A `cwd` key that is present but not a string (`null`, a number, an
    // object) must not fall through to `cwd: None` — `WorkspaceEscape`
    // treats `None` as "nothing to check" (allow) rather than "unevaluable"
    // (deny), so this would otherwise bypass the category (code review).
    let params = json!({"command": "ls -la", "cwd": null});
    assert_eq!(
        build_codex_payload("item/commandExecution/requestApproval", &params),
        ApprovalRequestPayload::CodexUnevaluable
    );
}

#[test]
fn unrecognized_method_is_unevaluable() {
    assert_eq!(
        build_codex_payload("item/permissions/requestApproval", &json!({})),
        ApprovalRequestPayload::CodexUnevaluable
    );
}

/// Codex starts its MCP servers in the background and reports each one's state; a turn that
/// begins before HaexVault's is ready has no HaexVault tools. Only HaexVault's own server, and only a
/// finished start, counts.
#[test]
fn the_start_of_haexs_mcp_server_is_read_from_its_status_notification() {
    let method = "mcpServer/startupStatus/updated";
    let status = |name: &str, status: &str| json!({"name": name, "status": status});

    assert_eq!(
        haex_startup_of(method, &status("haex", "ready")),
        Some(HaexStartup::Ready)
    );
    assert_eq!(
        haex_startup_of(method, &status("haex", "failed")),
        Some(HaexStartup::Failed)
    );
    assert_eq!(
        haex_startup_of(method, &status("haex", "cancelled")),
        Some(HaexStartup::Failed)
    );
    // Still starting: not a result.
    assert_eq!(haex_startup_of(method, &status("haex", "starting")), None);
    // Another server, another notification, a notification without a status: not ours.
    assert_eq!(haex_startup_of(method, &status("other", "ready")), None);
    assert_eq!(
        haex_startup_of("turn/started", &status("haex", "ready")),
        None
    );
    assert_eq!(haex_startup_of(method, &json!({"name": "haex"})), None);
}

/// Spec 102 FR-001, FR-002, FR-005: the web block comes after the catalog's switches and before
/// the subcommand, `computer_use` stays, and the block sets no variable beyond containment.
#[test]
fn the_command_carries_the_web_block_before_the_subcommand() {
    let dir = tempfile::TempDir::new().unwrap();
    let runtime = DelegateRuntime::for_stub("codex", dir.path().join("stub-codex"), dir.path());
    let run = runtime.run_folder().unwrap();
    let cmd = build_command(&runtime, &run);
    let args: Vec<String> = cmd
        .as_std()
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let subcommand = args.iter().position(|a| a == "app-server").unwrap();
    let block = super::web_block::codex_args();
    let start = args
        .windows(block.len())
        .position(|window| window == block.as_slice())
        .expect("the web block");
    assert!(start + block.len() <= subcommand);
    assert!(start >= runtime.vendor.config_args.len());
    assert!(!args.iter().any(|a| a == "computer_use"));

    let mut contained = std::process::Command::new(&runtime.executable);
    runtime.contain(&mut contained, &run);
    let envs = |cmd: &std::process::Command| {
        let mut envs: Vec<_> = cmd
            .get_envs()
            .map(|(k, v)| (k.to_owned(), v.map(|v| v.to_owned())))
            .collect();
        envs.sort();
        envs
    };
    assert_eq!(envs(cmd.as_std()), envs(&contained));
}

/// Spec 102 FR-007: a switch the program refused at start reaches the person with its own words;
/// a typed reason stays as it is.
#[test]
fn a_failed_start_carries_the_programs_stderr() {
    let error = with_stderr(
        AdapterError::Http {
            reason: "failed to read app-server response to initialize: eof".into(),
        },
        "Error: Unknown feature flag: browser_use\n",
    );
    assert!(
        error
            .to_string()
            .contains("Unknown feature flag: browser_use"),
        "{error}"
    );
    let typed = with_stderr(
        AdapterError::Unavailable {
            reason:
                "codex started without its web block (browser_use is enabled); nothing was run."
                    .into(),
        },
        "noise",
    );
    assert!(!typed.to_string().contains("noise"));
    let quiet = with_stderr(AdapterError::Http { reason: "x".into() }, "  \n");
    assert!(matches!(quiet, AdapterError::Http { reason } if reason == "x"));
}

/// Spec 122 FR-010: a version that is not tested starts only where nothing has to be asked.
#[tokio::test]
async fn an_untested_version_is_refused_before_anything_starts_where_the_profile_asks() {
    for mode in [AutonomyMode::Standard, AutonomyMode::GatedPermissive] {
        let dir = tempfile::TempDir::new().unwrap();
        let mut runtime =
            DelegateRuntime::for_stub("codex", dir.path().join("stub-codex"), dir.path());
        runtime.approvals_verified = false;
        let request = ChatRequest {
            sampling: Default::default(),
            model_id: "gpt-5.5".to_string(),
            thread_id: None,
            system_prompt: None,
            messages: Vec::new(),
            reasoning_requested: false,
            max_new_tokens: None,
            tools: Vec::new(),
            autonomy_mode: mode,
            autonomy_deny: Default::default(),
            reasoning_option: Default::default(),
            capabilities: Default::default(),
        };
        let context = DelegateChatContext {
            pending_tool_approvals: Default::default(),
            emit: std::sync::Arc::new(|_event: &str, _payload: serde_json::Value| {}),
            database: None,
            children: Default::default(),
            haex: None,
            deny_rules: Vec::new(),
            tools: None,
        };

        // No credentials: the refusal comes before they are looked at.
        let started =
            spawn_codex_app_server(runtime, Vec::new(), request, context, "codex".into(), None)
                .await;

        assert!(
            matches!(&started, Err(AdapterError::Unavailable { reason })
                if reason == "delegate.approvals_unverified: codex"),
            "{mode:?}"
        );
    }
}
