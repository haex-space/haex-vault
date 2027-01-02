//! A catalog action that runs in Rust (ADR 0011, spec 044 research R1). The definition comes from
//! the frontend like every other action (`runner: 'native'`); the call goes to an executor
//! registered at startup instead of through the [`super::action_bridge::ActionBridge`], so it works
//! without a window (FR-034). Source and risk class are those of an
//! [`super::action_tool::ActionTool`]. Each call carries who calls and in which approval mode
//! ([`NativeCall`], spec 065 research R8): the chat passes the built-in agent and the chat's mode,
//! the MCP access an external agent and its own mode.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::future::BoxFuture;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::permission::PermissionMode;
use crate::caller::Caller;
use crate::locks::lock_or_recover;

use super::action_tool::{error_content, AgentActionDef, ACTION_SOURCE};
use super::{RiskClass, Tool, ToolImage, ToolResult};

/// Why a native action failed, as the model sees it: the same `code`, `field` and `message` an
/// action of the window reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeError {
    pub code: String,
    pub field: Option<String>,
    pub message: String,
}

impl NativeError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            field: None,
            message: message.into(),
        }
    }

    /// Input the executor could not use; `field` names it when one field is at fault.
    pub fn invalid_input(field: Option<&str>, message: impl Into<String>) -> Self {
        Self {
            code: "invalid_input".to_owned(),
            field: field.map(str::to_owned),
            message: message.into(),
        }
    }
}

/// What the model should do after a native action failed with `code` (spec 082 FR-014); the
/// message says what went wrong, this says how to go on.
fn native_next(code: &str) -> &'static str {
    match code {
        "invalid_input" => "Correct the input as the message says and call again.",
        "not_found" | "no_matching_entry" | "unknown_action" => {
            "Look up the right one first with a reading action or find_actions; do not guess."
        }
        "forbidden_for_agents"
        | "not_allowed"
        | "site_not_allowed"
        | "site_blocked"
        | "blocked_address"
        | "blocked_by_filter"
        | "read_only_site"
        | "no_write_rights"
        | "file_not_allowed"
        | "screenshot_blocked"
        | "sync_rules_not_granted" => {
            "Do not call it again; tell the user they can do it themselves."
        }
        "user_declined" | "denied_by_user" => {
            "Do not propose it again: answer with what you have, or ask the user how to go on."
        }
        "paused" => {
            "The user moved the pointer. Ask them to press 'Continue' and wait for their answer."
        }
        "no_session" => "Call desktop.session.start first, if the user still wants it.",
        "passwords_open" => {
            "Wait a moment and look again. If refused again, ask the user to close or answer what is \
             on the screen."
        }
        "cover_not_ready" => {
            "Wait a moment and look again. If refused again, tell the user it did not work."
        }
        _ => "Tell the user it did not work; do not repeat the same call.",
    }
}

/// What a native action gives the model: its result, and images to show it (`files.read`).
#[derive(Debug, Clone, PartialEq)]
pub struct NativeReply {
    pub result: Value,
    pub images: Vec<ToolImage>,
    /// What the agent log names as the call's target, when the input does not say it well (the
    /// website of a browser tab, spec 065).
    pub target: Option<String>,
}

impl From<Value> for NativeReply {
    fn from(result: Value) -> Self {
        Self {
            result,
            images: Vec::new(),
            target: None,
        }
    }
}

/// Who calls a native action, and in which approval mode. Set by the entrance (the chat or the MCP
/// access), never taken from the input (ADR 0007).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCall {
    pub caller: Caller,
    pub mode: PermissionMode,
}

impl NativeCall {
    /// A call of the built-in agent in `mode`.
    pub fn builtin(mode: PermissionMode) -> Self {
        Self {
            caller: Caller::BuiltinAgent,
            mode,
        }
    }
}

/// Refuses a call that is not the built-in agent's, for executors that serve only it (the share
/// and sync rule actions).
pub fn builtin_only(call: &NativeCall) -> Result<(), NativeError> {
    if call.caller == Caller::BuiltinAgent {
        Ok(())
    } else {
        Err(NativeError::new(
            "forbidden_for_agents",
            "This action is not available to this agent.",
        ))
    }
}

/// Reads the chat's approval mode when a call of the built-in agent starts.
pub type ModeSource = Arc<dyn Fn() -> BoxFuture<'static, PermissionMode> + Send + Sync>;

/// Runs the native actions of one area (`files.*`). The caller comes with each call
/// ([`NativeCall`]), never from the input (ADR 0007).
#[async_trait]
pub trait NativeExecutor: Send + Sync {
    /// The action ids it runs.
    fn action_ids(&self) -> &'static [&'static str];

    /// The action ids for which the executor performs confirmation itself on every call.
    fn confirming_action_ids(&self) -> &'static [&'static str] {
        &[]
    }

    /// The action ids whose every call needs the user's approval; Plan mode still blocks their
    /// non-safe effects through the global permission policy.
    fn always_asking_action_ids(&self) -> &'static [&'static str] {
        &[]
    }

    /// Whether it runs calls of external agents (spec 021) as themselves; an executor that serves
    /// only the built-in agent is never offered to them.
    fn serves_external_agents(&self) -> bool {
        false
    }

    /// The action ids of it that an external agent may call: all or none, unless the executor
    /// keeps some for the built-in agent.
    fn external_action_ids(&self) -> &'static [&'static str] {
        if self.serves_external_agents() {
            self.action_ids()
        } else {
            &[]
        }
    }

    async fn run(
        &self,
        action_id: &str,
        input: Value,
        call: &NativeCall,
        cancel: &CancellationToken,
    ) -> Result<NativeReply, NativeError>;
}

/// The executors of this process by action id; filled in `setup()`. Cheap to clone.
#[derive(Clone, Default)]
pub struct NativeExecutors {
    by_id: Arc<Mutex<HashMap<&'static str, Arc<dyn NativeExecutor>>>>,
    mode: Arc<Mutex<Option<ModeSource>>>,
}

impl NativeExecutors {
    /// Where calls of the built-in agent read the chat's approval mode; set in `setup()`.
    pub fn set_mode_source(&self, source: ModeSource) {
        *lock_or_recover(&self.mode) = Some(source);
    }

    /// The chat's approval mode now; Manuell, the safest, when no source is set.
    pub async fn builtin_mode(&self) -> PermissionMode {
        let source = lock_or_recover(&self.mode).clone();
        match source {
            Some(source) => source().await,
            None => PermissionMode::Manual,
        }
    }

    /// Adds `executor` under each of its ids; a later one wins an id.
    pub fn add(&self, executor: Arc<dyn NativeExecutor>) {
        let mut by_id = lock_or_recover(&self.by_id);
        for id in executor.action_ids() {
            by_id.insert(id, executor.clone());
        }
    }

    pub fn get(&self, action_id: &str) -> Option<Arc<dyn NativeExecutor>> {
        lock_or_recover(&self.by_id).get(action_id).cloned()
    }

    /// The ids whose executor runs calls of external agents.
    pub fn external_ids(&self) -> HashSet<&'static str> {
        lock_or_recover(&self.by_id)
            .iter()
            .filter(|(id, executor)| executor.external_action_ids().contains(*id))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Every id with an executor.
    pub fn ids(&self) -> Vec<&'static str> {
        lock_or_recover(&self.by_id).keys().copied().collect()
    }
}

pub struct NativeActionTool {
    def: AgentActionDef,
    executor: Arc<dyn NativeExecutor>,
    executors: NativeExecutors,
}

impl NativeActionTool {
    pub fn new(
        def: AgentActionDef,
        executor: Arc<dyn NativeExecutor>,
        executors: NativeExecutors,
    ) -> Self {
        Self {
            def,
            executor,
            executors,
        }
    }
}

#[async_trait]
impl Tool for NativeActionTool {
    fn name(&self) -> &str {
        &self.def.tool_name
    }

    fn description(&self) -> &str {
        &self.def.description
    }

    fn source(&self) -> &'static str {
        ACTION_SOURCE
    }

    fn input_schema(&self) -> Value {
        self.def.input_schema.clone()
    }

    fn risk_class(&self) -> RiskClass {
        self.def.effect.risk_class()
    }

    fn action_definition(&self) -> Option<&AgentActionDef> {
        Some(&self.def)
    }

    fn always_ask(&self) -> bool {
        self.executor
            .always_asking_action_ids()
            .contains(&self.def.action_id.as_str())
    }

    fn plan_blocks_when_always_asking(&self) -> bool {
        self.always_ask()
    }

    fn confirms_itself(&self) -> bool {
        self.def.confirms_itself
            && self
                .executor
                .confirming_action_ids()
                .contains(&self.def.action_id.as_str())
    }

    async fn execute(&self, input: Value, cancel: CancellationToken) -> ToolResult {
        let call = NativeCall::builtin(self.executors.builtin_mode().await);
        let run = self
            .executor
            .run(&self.def.action_id, input, &call, &cancel);
        let outcome = tokio::select! {
            biased;
            _ = cancel.cancelled() => return ToolResult::error("tool_call_cancelled"),
            outcome = run => outcome,
        };
        match outcome {
            Ok(reply) => ToolResult::ok(reply.result.to_string()).with_images(reply.images),
            Err(error) => ToolResult::error(error_content(
                &error.code,
                error.field.as_deref(),
                &error.message,
                Some(native_next(&error.code)),
            )),
        }
    }
}
