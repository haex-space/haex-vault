//! One tool call of an external agent (spec 021 FR-014, FR-015, FR-021 to FR-023, FR-028, FR-029,
//! contracts/mcp-surface.md): checked again against the agent's rights, held to four running calls
//! per agent, let through, asked about or refused by the agent's approval mode, run by the window's
//! action runner as caller `externalAgent`, written to the agent log, and turned into an MCP result.
//! A tool of an extension takes the same way and runs over the extension's own connection, where
//! the stricter of the agent's approval mode and the tool's own setting wins (US4, FR-018), and so
//! does haex-vault's command tool, which is `Risky` (US5, FR-012). What a call reaches is `callee.rs`,
//! what it answers `results.rs`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::{Map, Value};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::agent_log::{self, NewEntry, Outcome};
use super::callee::{Callee, Tools};
use super::command_tool;
use super::connection::now_millis;
use super::extension_tools;
use super::grants::{DataRights, Reach, Rights};
use super::hello::CloseReason;
use super::live::Link;
use super::memory_calls;
use super::prompts::{
    call_gate, extension_gate, CallDecision, CallEffect, CallQuestion, PromptClosed,
    PromptClosedReason,
};
use super::redact::{redact, target_of};
use super::registry;
use super::results::{error_result, into_result, native_result, not_allowed, unavailable};
use super::server::{Core, Notice};
use super::session::SessionAgent;
use crate::caller::Caller;
use crate::chat::tools::action_bridge::ActionCaller;
use crate::chat::tools::action_tool::{ActionEffect, ActionRunner, AgentActionDef};
use crate::chat::tools::native_action::{NativeCall, NativeExecutor};
use crate::chat::tools::permission::{Decision, PermissionMode};
use crate::locks::lock_or_recover;
use crate::prompt_park::PromptEnd;

/// The tool an agent sees for an action: the same name, description and schema as the built-in
/// agent gets (FR-013), with hints about its effect.
pub fn tool_of(def: &AgentActionDef) -> Tool {
    let schema = match &def.input_schema {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    };
    Tool::new(def.tool_name.clone(), def.description.clone(), schema).with_annotations(
        ToolAnnotations::new()
            .read_only(def.effect == ActionEffect::Read)
            .destructive(def.effect == ActionEffect::Destructive),
    )
}

/// The running calls of each agent (FR-029, research R11), across its connections.
#[derive(Default)]
pub struct CallSlots {
    agents: Mutex<HashMap<Uuid, Arc<Semaphore>>>,
}

impl CallSlots {
    /// A slot for one call of `agent`, waiting up to `wait`; `None` when all stay taken.
    pub async fn acquire(
        &self,
        agent: Uuid,
        max: usize,
        wait: Duration,
    ) -> Option<OwnedSemaphorePermit> {
        let slots = Arc::clone(
            lock_or_recover(&self.agents)
                .entry(agent)
                .or_insert_with(|| Arc::new(Semaphore::new(max))),
        );
        tokio::time::timeout(wait, slots.acquire_owned())
            .await
            .ok()?
            .ok()
    }
}

/// What decides the tools of `agent` besides its stored rights, as the vault says now: the groups
/// `files` and `contacts` of its agent profile (spec 083 FR-032, FR-033) and the native actions that
/// serve external agents. A failed read opens no data scope.
pub async fn reach(core: &Core, agent: Uuid) -> Reach {
    rights_now(core, agent).await.1
}

/// The rights of `agent` as the vault says now, none when it is gone, and its [`reach`].
async fn rights_now(core: &Core, agent: Uuid) -> (Rights, Reach) {
    let device = core.device;
    let (rights, data) = core
        .db
        .read(move |q| registry::load_rights(q, device, agent))
        .await
        .map(|rights| {
            let data = DataRights::of(&rights.files.grants(), &rights.contacts.rows());
            (rights, data)
        })
        .unwrap_or_else(|error| {
            log::warn!("mcp server: could not read an agent's rights: {error}");
            (Rights::default(), DataRights::default())
        });
    let reach = Reach {
        data,
        native: core.native.external_ids(),
    };
    (rights, reach)
}

/// Whether the rights `agent` has now still cover `tool_name`.
async fn still_permitted(
    core: &Core,
    agent: &SessionAgent,
    tools: &Tools<'_>,
    tool_name: &str,
) -> bool {
    let (rights, reach) = rights_now(core, agent.id).await;
    Callee::permitted(tools, &rights, &reach, tool_name).is_some()
}

/// Runs `tool_name` for `agent` when its rights and its approval mode let it, and logs the call.
/// `seen` says the agent's tool list held the tool during this connection: when it is gone since,
/// its extension was removed and the call is `unavailable` (US4 scenario 4).
pub async fn call(
    core: &Core,
    agent: &SessionAgent,
    link: &Link,
    tool_name: &str,
    arguments: Option<Map<String, Value>>,
    seen: bool,
    cancel: &CancellationToken,
) -> CallToolResult {
    let catalog = core.catalog.snapshot();
    let extensions = core.extension_tools.snapshot();
    let reach = reach(core, agent.id).await;
    let input = Value::Object(arguments.unwrap_or_default());
    let tools = Tools {
        catalog: &catalog,
        extensions: &extensions,
        command: core.command_tool.as_ref(),
    };
    let known = Callee::find(&tools, tool_name);
    let shown = redact(&known.map_or(Value::Null, Callee::input_schema), &input);
    let mut entry = NewEntry {
        tool: tool_name.to_owned(),
        effect: known.map(Callee::effect),
        target: target_of(&shown),
        input: Some(shown.to_string()),
        outcome: Outcome::DeniedRights,
        asked: false,
    };
    let callee = Callee::permitted(&tools, &agent.rights, &reach, tool_name);
    let Some(callee) = callee else {
        let result = if known.is_none() && seen {
            entry.outcome = Outcome::Unavailable;
            unavailable()
        } else {
            not_allowed()
        };
        record(core, agent.id, &entry).await;
        return result;
    };
    let Some(_slot) = core
        .slots
        .acquire(agent.id, core.limits.max_calls, core.limits.call_wait)
        .await
    else {
        entry.outcome = Outcome::TooMany;
        record(core, agent.id, &entry).await;
        return error_result(
            "too_many_calls",
            "Too many calls of this agent are running.",
            None,
        );
    };
    // The MCP connection can outlive changes to both the agent's own approval mode and the
    // chat-wide permission mode. Read both for each call so a live Codex/Claude delegate cannot
    // keep using a mode that the user has since tightened. The chat-wide mode binds delegates
    // only: an external agent always runs in Auto and the agent profile decides what it may do
    // (spec 021 FR-021, ADR-0006), whatever the chat is set to.
    let device = core.device;
    let agent_id = agent.id;
    let current_mode = core
        .db
        .read(move |q| {
            Ok(registry::get(q, device, agent_id)?
                .filter(|current| current.status == registry::AgentStatus::Registered)
                .map(|current| (current.mode, current.kind)))
        })
        .await;
    let (current_mode, kind) = match current_mode {
        Ok(Some(current)) => current,
        Ok(None) => {
            record(core, agent.id, &entry).await;
            return not_allowed();
        }
        Err(error) => {
            log::warn!("mcp server: could not read an agent's current approval mode: {error}");
            record(core, agent.id, &entry).await;
            return not_allowed();
        }
    };
    let (agent_decision, risk, confirms_itself) = match callee {
        Callee::Action(def) => {
            let confirms_itself = native_executor(core, def).is_some_and(|executor| {
                def.confirms_itself
                    && executor
                        .confirming_action_ids()
                        .contains(&def.action_id.as_str())
            });
            (
                call_gate(current_mode, def, confirms_itself),
                def.effect.risk_class(),
                confirms_itself,
            )
        }
        Callee::Extension(tool) | Callee::Command(tool) => (
            extension_gate(current_mode, tool.risk_class(), tool.always_ask()),
            tool.risk_class(),
            false,
        ),
    };
    let chat_mode = if chat_mode_binds(kind) {
        Some(crate::chat::tools::permission::read_from_vault(&core.db).await)
    } else {
        None
    };
    let chat_decision = chat_mode
        .map(|mode| crate::chat::tools::permission::decide_for_tool(mode, risk, confirms_itself));
    // The mode a native executor decides by (it asks the user itself in Manual): the one that
    // holds now, not the one the session started with.
    let native_mode = stricter_mode(current_mode.permission_mode(), chat_mode);
    let mut decision = combine(agent_decision, chat_decision);
    // Spec 097 FR-018, FR-019: a delegate's write of the memory follows the rule of the built-in
    // agent; an agent outside haex-vault has no right to it and never gets here.
    let writes_memory = memory_calls::writes_memory(callee) && chat_mode_binds(kind);
    if writes_memory {
        decision = memory_calls::decide(core, agent.delegate_thread).await;
    }
    let (result, contact_share) = match decision {
        Decision::Deny => {
            entry.outcome = Outcome::DeniedPlan;
            let result = error_result(
                "plan_mode",
                "The approval mode of this agent only lets reading actions run.",
                None,
            );
            (result, false)
        }
        Decision::Allow => {
            memory_calls::tracing_shares(run(
                core,
                agent,
                callee,
                input,
                native_mode,
                cancel,
                &mut entry,
            ))
            .await
        }
        Decision::Ask => {
            // The page as stored now: the question shows it and the answer is bound to it.
            let approved = if writes_memory {
                match memory_calls::snapshot(core, &input).await {
                    Ok(page) => Some(page),
                    Err(result) => {
                        entry.outcome = Outcome::Error;
                        record(core, agent.id, &entry).await;
                        return *result;
                    }
                }
            } else {
                None
            };
            let mut question = question(agent, callee, entry.target.clone(), shown);
            question.memory_page = approved.as_ref().map(memory_calls::shown);
            match ask(core, &question, cancel).await {
                // The question may have waited for long; a right taken away meanwhile counts.
                Ok(CallDecision::Allow)
                    if !still_permitted(core, agent, &tools, tool_name).await =>
                {
                    entry.asked = true;
                    entry.outcome = Outcome::DeniedRights;
                    (not_allowed(), false)
                }
                Ok(CallDecision::Allow) => {
                    entry.asked = true;
                    let work = run(core, agent, callee, input, native_mode, cancel, &mut entry);
                    memory_calls::tracing_shares(memory_calls::bound(approved, work)).await
                }
                Ok(CallDecision::Deny) => {
                    entry.asked = true;
                    entry.outcome = Outcome::DeniedUser;
                    let message = if writes_memory {
                        "The user declined this call. Nothing was written to the memory."
                    } else {
                        "The user declined this call."
                    };
                    (error_result("user_declined", message, None), false)
                }
                // A revocation ends the prompt with a refusal (FR-027).
                Err(PromptEnd::Cancelled) if link.reason() == Some(CloseReason::Revoked) => {
                    entry.outcome = Outcome::DeniedRights;
                    (not_allowed(), false)
                }
                Err(_) => {
                    entry.outcome = Outcome::Unavailable;
                    (unavailable(), false)
                }
            }
        }
    };
    // Spec 097 FR-019: what the call brought marks the delegate's conversation.
    memory_calls::mark_after(
        core,
        agent.delegate_thread,
        callee,
        tool_name,
        entry.outcome,
        contact_share,
    )
    .await;
    record(core, agent.id, &entry).await;
    result
}

/// Whether the chat-wide permission mode also governs the calls of an agent of this kind. A
/// delegate is a model of the chat and follows it; an external agent runs in Auto whatever the
/// chat is set to (spec 021 FR-021, ADR-0006).
pub(crate) fn chat_mode_binds(kind: registry::AgentKind) -> bool {
    kind != registry::AgentKind::External
}

/// The stricter of the agent's own verdict and the chat's (`None` when the chat does not bind).
pub(crate) fn combine(agent: Decision, chat: Option<Decision>) -> Decision {
    match (agent, chat) {
        (Decision::Deny, _) | (_, Some(Decision::Deny)) => Decision::Deny,
        (Decision::Ask, _) | (_, Some(Decision::Ask)) => Decision::Ask,
        _ => Decision::Allow,
    }
}

/// The mode a native executor runs a call in: the agent's own mode, tightened by the chat's when
/// the chat binds the agent. Manual wins because only an executor that sees it asks the user;
/// Plan blocks changing calls before this point, while safe calls may reach the executor in Plan.
pub(crate) fn stricter_mode(own: PermissionMode, chat: Option<PermissionMode>) -> PermissionMode {
    match (own, chat) {
        (PermissionMode::Manual, _) | (_, Some(PermissionMode::Manual)) => PermissionMode::Manual,
        (PermissionMode::Plan, _) | (_, Some(PermissionMode::Plan)) => PermissionMode::Plan,
        _ => PermissionMode::Auto,
    }
}

/// Asks the window and closes the prompt there when it ends without an answer.
async fn ask(
    core: &Core,
    question: &CallQuestion,
    cancel: &CancellationToken,
) -> Result<CallDecision, PromptEnd> {
    let mut request_id = String::new();
    let answer = core
        .calls
        .ask(question, cancel, |id| request_id = id.to_owned())
        .await;
    let reason = match &answer {
        Ok(_) => PromptClosedReason::Answered,
        Err(_) => PromptClosedReason::Cancelled,
    };
    (core.notify)(Notice::PromptClosed(PromptClosed { request_id, reason }));
    answer
}

/// What the call prompt shows about `callee`. A tool of an extension is named with its extension.
fn question(
    agent: &SessionAgent,
    callee: Callee<'_>,
    target: Option<String>,
    shown: Value,
) -> CallQuestion {
    let (action_id, titles, secret) = callee.described();
    CallQuestion {
        agent_id: agent.id.to_string(),
        client_name: agent.client_name.clone(),
        action_id,
        titles,
        effect: CallEffect::from(callee.effect()),
        target,
        input: shown,
        secret,
        delegate_thread_id: agent.delegate_thread.map(|thread| thread.to_string()),
        memory_page: None,
    }
}

async fn run(
    core: &Core,
    agent: &SessionAgent,
    callee: Callee<'_>,
    input: Value,
    mode: PermissionMode,
    cancel: &CancellationToken,
    entry: &mut NewEntry,
) -> CallToolResult {
    let def = match callee {
        Callee::Action(def) => def,
        Callee::Extension(tool) => {
            // The extension's frame learns nothing about the agent (research R5).
            let (result, outcome) =
                extension_tools::result(tool.execute(input, cancel.clone()).await);
            entry.outcome = outcome;
            return result;
        }
        Callee::Command(tool) => {
            let (result, outcome) = command_tool::result(tool.execute(input, cancel.clone()).await);
            entry.outcome = outcome;
            return result;
        }
    };
    if let Some(executor) = native_executor(core, def) {
        let call = NativeCall {
            caller: Caller::ExternalAgent {
                id: agent.id.to_string(),
            },
            mode,
        };
        let (result, outcome) = tokio::select! {
            biased;
            _ = cancel.cancelled() => (unavailable(), Outcome::Unavailable),
            reply = executor.run(&def.action_id, input, &call, cancel) => {
                if let Some(target) = reply.as_ref().ok().and_then(|reply| reply.target.clone()) {
                    entry.target = Some(target);
                }
                native_result(reply)
            }
        };
        entry.outcome = outcome;
        return result;
    }
    let caller = ActionCaller::ExternalAgent {
        agent_id: agent.id.to_string(),
    };
    let reply = core
        .bridge
        .call_as(caller, &def.action_id, input, cancel)
        .await;
    let (result, outcome) = into_result(reply);
    entry.outcome = outcome;
    result
}

/// The Rust executor of a native action (ADR 0011); it runs without the window.
fn native_executor(core: &Core, def: &AgentActionDef) -> Option<Arc<dyn NativeExecutor>> {
    (def.runner == Some(ActionRunner::Native))
        .then(|| core.native.get(&def.action_id))
        .flatten()
}

/// Writes one log entry; a failed write only warns, the call has happened.
async fn record(core: &Core, agent: Uuid, entry: &NewEntry) {
    let device = core.device;
    let entry = entry.clone();
    let now = now_millis();
    if let Err(error) = core
        .db
        .write(move |tx| agent_log::write(tx, device, agent, &entry, now))
        .await
    {
        log::warn!("mcp server: could not write the agent log: {error}");
    }
}
