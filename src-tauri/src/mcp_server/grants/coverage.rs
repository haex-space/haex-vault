//! Decides which actions and tools an agent's rights cover, which it is offered and which tool call it may make.

use super::super::memory_rights::{MemoryLevel, MEMORY_READ_SCOPE, MEMORY_WRITE_SCOPE};
use super::{
    AccessLevel, DataRights, OperateLevel, PasswordLevel, Rights, BROWSER_SCOPE, PASSWORD_SCOPES,
};
use crate::brain::tools::{KNOWLEDGE_PROPOSE_SCOPE, VERIFY};
use crate::chat::action_commands::GUARDRAILS_SCOPE;
use crate::chat::tools::action_tool::{ActionEffect, ActionRunner, AgentActionDef};
use crate::chat::tools::Tool;
use std::collections::HashSet;
use std::sync::Arc;
use uuid::Uuid;

/// What decides an agent's tools besides its stored rights, read fresh for each list and call.
#[derive(Debug, Clone, Default)]
pub struct Reach {
    pub data: DataRights,
    /// The native actions whose executor serves external agents.
    pub native: HashSet<&'static str>,
}

/// Whether `rights` cover `def`. Whether a covered call asks first is the approval mode's matter
/// (`prompts::call_gate`).
pub(super) fn covers(rights: &Rights, reach: &Reach, def: &AgentActionDef) -> bool {
    // A native executor that serves only the built-in agent would refuse the call.
    if def.runner == Some(ActionRunner::Native) && !reach.native.contains(def.action_id.as_str()) {
        return false;
    }
    // `brain-kb` lets an agent re-check a quote only when it may also propose (haex-brain
    // contracts/knowledge-access.md), so without that the tool would only be refused.
    if def.action_id == VERIFY
        && !covers_operate(rights, KNOWLEDGE_PROPOSE_SCOPE, ActionEffect::Write)
    {
        return false;
    }
    covers_scope(rights, reach.data, def)
}

/// Whether the rights of an agent profile cover `def` for the local agent (spec 083 FR-017): the
/// same decision as for an external agent, except that the native executors all serve it, and the
/// files and contacts (`files.*`, `contacts.*`, `files.shares`) keep the gate they had, which their
/// executors apply to each call (`agent_file_permissions` for `builtin`, 044 Stage 1).
pub fn covers_local(rights: &Rights, def: &AgentActionDef) -> bool {
    if def.scope == GUARDRAILS_SCOPE {
        return false;
    }
    if def.scope.starts_with("files.") || def.scope.starts_with("contacts.") {
        return true;
    }
    covers_scope(rights, DataRights::default(), def)
}

/// The decision by scope, shared by [`covers`] and [`covers_local`].
pub(super) fn covers_scope(rights: &Rights, data: DataRights, def: &AgentActionDef) -> bool {
    if def.scope == GUARDRAILS_SCOPE {
        return false;
    }
    // The browser tools check the website of each call themselves (spec 065 research R8).
    if def.scope == BROWSER_SCOPE {
        return rights.browser.is_some();
    }
    // The password manager checks each entry against the group's tags (034 FR-029).
    if PASSWORD_SCOPES.contains(&def.scope.as_str()) {
        return rights.passwords.is_some();
    }
    // The memory: its group decides alone; its executor checks nothing further (spec 097 FR-005).
    if def.scope == MEMORY_READ_SCOPE {
        return !rights.memory.is_off();
    }
    if def.scope == MEMORY_WRITE_SCOPE {
        return rights.memory == MemoryLevel::ReadWrite;
    }
    // The screen: its group decides, and each session asks the user on top (spec 126).
    if let Some(open) = rights.desktop.covers(&def.scope) {
        return open;
    }
    // Files and contacts: their executors check each call against the same rows.
    if let Some(open) = data.covers(&def.scope) {
        return open && def.runner == Some(ActionRunner::Native);
    }
    covers_operate(rights, &def.scope, def.effect)
}

fn covers_operate(rights: &Rights, scope: &str, effect: ActionEffect) -> bool {
    match rights.operate.get(scope) {
        None => false,
        Some(OperateLevel::Read) => effect == ActionEffect::Read,
        Some(OperateLevel::Write) => true,
    }
}

/// Whether `rights` give everything in the area of `scope`, for the window's own commands: they run
/// as the user and know neither tags nor groups, so a right with a limit gives nothing here (spec
/// 126 `contracts/input-gate.md`).
pub fn covers_whole_area(rights: &Rights, scope: &str, effect: ActionEffect) -> bool {
    match scope {
        // Reading takes no right to change anything, and it includes the secrets.
        scope if PASSWORD_SCOPES.contains(&scope) => {
            rights.passwords.as_ref().is_some_and(|passwords| {
                passwords.tags.is_none()
                    && (passwords.level == PasswordLevel::ReadWrite || effect == ActionEffect::Read)
            })
        }
        "contacts.read" | "contacts.write" => {
            let level = rights.contacts.all;
            rights.contacts.groups.is_empty()
                && (level == Some(AccessLevel::ReadWrite)
                    || level == Some(AccessLevel::Read) && effect == ActionEffect::Read)
        }
        MEMORY_READ_SCOPE => !rights.memory.is_off() && effect == ActionEffect::Read,
        MEMORY_WRITE_SCOPE => rights.memory == MemoryLevel::ReadWrite,
        // Everything else has no right over a whole area: files name each storage, the browser each
        // website, and the guardrails are never a right.
        _ => scope != GUARDRAILS_SCOPE && covers_operate(rights, scope, effect),
    }
}

/// The actions of `catalog` an agent with `rights` sees (FR-012, FR-013).
pub fn offers<'a>(
    rights: &Rights,
    reach: &Reach,
    catalog: &'a [AgentActionDef],
) -> Vec<&'a AgentActionDef> {
    catalog
        .iter()
        .filter(|def| covers(rights, reach, def))
        .collect()
}

/// The action behind `tool_name`, if the agent may call it (FR-014); checked again on every call,
/// independent of the list the agent saw.
pub fn check<'a>(
    rights: &Rights,
    reach: &Reach,
    catalog: &'a [AgentActionDef],
    tool_name: &str,
) -> Option<&'a AgentActionDef> {
    catalog
        .iter()
        .find(|def| def.tool_name == tool_name)
        .filter(|def| covers(rights, reach, def))
}

/// Whether `rights` cover a tool of an extension (FR-018); haex-vault's own tools have no origin and
/// are never covered here.
pub fn covers_extension_tool(rights: &Rights, tool: &dyn Tool) -> bool {
    tool.origin()
        .and_then(|origin| Uuid::parse_str(&origin.extension_id).ok())
        .is_some_and(|id| rights.all_extensions || rights.extensions.contains(&id))
}

/// The extension tools an agent with `rights` sees (US4).
pub fn extension_offers<'a>(rights: &Rights, tools: &'a [Arc<dyn Tool>]) -> Vec<&'a Arc<dyn Tool>> {
    tools
        .iter()
        .filter(|tool| covers_extension_tool(rights, tool.as_ref()))
        .collect()
}

/// The extension tool behind `tool_name`, if the agent may call it; checked again on every call.
pub fn check_extension_tool<'a>(
    rights: &Rights,
    tools: &'a [Arc<dyn Tool>],
    tool_name: &str,
) -> Option<&'a Arc<dyn Tool>> {
    tools
        .iter()
        .find(|tool| tool.name() == tool_name)
        .filter(|tool| covers_extension_tool(rights, tool.as_ref()))
}
