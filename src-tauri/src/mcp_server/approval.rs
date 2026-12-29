//! Whether a permitted call of an agent runs, is asked about or refused, by the approval modes as
//! the vault says now (spec 021 FR-021). A call asks this before it runs, and again after the
//! user's yes, because its question may have waited for long.

use super::callee::Callee;
use super::dispatch::{chat_mode_binds, combine, native_executor, stricter_mode};
use super::memory_calls;
use super::prompts::{call_gate, extension_gate};
use super::registry;
use super::server::Core;
use super::session::SessionAgent;
use crate::chat::tools::permission::{self, Decision, PermissionMode};

pub(super) struct Approval {
    pub decision: Decision,
    /// The mode a native executor decides by (it asks the user itself in Manual).
    pub native_mode: PermissionMode,
    /// A delegate's write of the agent memory, which follows the rule of the built-in agent.
    pub writes_memory: bool,
}

/// `None` when the agent is not registered any more, or its mode cannot be read.
///
/// The MCP connection can outlive changes to both the agent's own approval mode and the chat-wide
/// permission mode. Both are read for each call, so a live Codex/Claude delegate cannot keep using
/// a mode that the user has since tightened. The chat-wide mode binds delegates only: an external
/// agent always runs in Auto and the agent profile decides what it may do (spec 021 FR-021,
/// ADR-0006), whatever the chat is set to.
pub(super) async fn now(core: &Core, agent: &SessionAgent, callee: Callee<'_>) -> Option<Approval> {
    let device = core.device;
    let agent_id = agent.id;
    let (current_mode, kind) = core
        .db
        .read(move |q| {
            Ok(registry::get(q, device, agent_id)?
                .filter(|current| current.status == registry::AgentStatus::Registered)
                .map(|current| (current.mode, current.kind)))
        })
        .await
        .unwrap_or_else(|error| {
            log::warn!("mcp server: could not read an agent's current approval mode: {error}");
            None
        })?;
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
        Some(permission::read_from_vault(&core.db).await)
    } else {
        None
    };
    let chat_decision =
        chat_mode.map(|mode| permission::decide_for_tool(mode, risk, confirms_itself));
    // Spec 097 FR-018, FR-019: a delegate's write of the memory follows the rule of the built-in
    // agent; an agent outside haex-vault has no right to it and never gets here.
    let writes_memory = memory_calls::writes_memory(callee) && chat_mode_binds(kind);
    let decision = if writes_memory {
        memory_calls::decide(core, agent.delegate_thread).await
    } else {
        combine(agent_decision, chat_decision)
    };
    Some(Approval {
        decision,
        native_mode: stricter_mode(current_mode.permission_mode(), chat_mode),
        writes_memory,
    })
}
