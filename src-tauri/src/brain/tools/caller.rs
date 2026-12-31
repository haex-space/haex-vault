//! Who calls a knowledge action, with which rights and as which actor of `brain-kb`
//! (haex-brain `contracts/knowledge-access.md`, "Actors and levels"): the built-in agent, or an
//! agent over haex-vault's MCP server (an Abo-Agent of the chat or one outside haex-vault), which
//! only reads and proposes.

use brain_core::actor::{AccessLevel, Actor};
use uuid::Uuid;

use super::{internal, profile_allows_scope, KNOWLEDGE_PROPOSE_SCOPE, PROPOSALS};
use crate::caller::Caller;
use crate::chat::tools::native_action::{builtin_only, NativeCall, NativeError};
use crate::mcp_server::grants::Rights;
use crate::mcp_server::registry;
use crate::vault_gate::VaultDb;

/// The actions an agent over the MCP server may call: those of `knowledge.read` and
/// `knowledge.propose`, never the user's decisions.
pub const AGENT_ACTION_IDS: &[&str] = &[
    "brain.ask",
    "brain.search",
    "brain.where.from",
    "brain.verify",
    "brain.disagreements",
    "brain.viewpoints",
    "brain.propose",
    "brain.proposals",
];

/// The agent of the call, `None` for the built-in one. Refuses every other caller, and an agent
/// that asks for an action of the user.
pub(super) fn agent_of(call: &NativeCall, action_id: &str) -> Result<Option<Uuid>, NativeError> {
    match &call.caller {
        Caller::ExternalAgent { id } if AGENT_ACTION_IDS.contains(&action_id) => {
            Uuid::parse_str(id).map(Some).map_err(internal)
        }
        _ => builtin_only(call).map(|()| None),
    }
}

/// The rights of the agent's profile now; none when they cannot be read.
pub(super) async fn agent_rights(db: &VaultDb, device: Uuid, agent: Uuid) -> Rights {
    match db
        .read(move |q| registry::load_rights(q, device, agent))
        .await
    {
        Ok(rights) => rights,
        Err(error) => {
            log::warn!("knowledge base: could not read an agent's rights: {error}");
            Rights::default()
        }
    }
}

/// The agent as `brain-kb` knows it. Its name is its id, which stays when it reports another name,
/// so it sees its own proposals and no one else's. It counts as one that may propose, which also
/// lets it fetch and re-check, only with the right to change in `knowledge.propose`; listing its
/// proposals needs the right to read there.
pub(super) fn agent_actor(
    agent: Uuid,
    rights: &Rights,
    action_id: &str,
) -> Result<Actor, NativeError> {
    let write = action_id != PROPOSALS;
    let level = if profile_allows_scope(rights, KNOWLEDGE_PROPOSE_SCOPE, write) {
        AccessLevel::ReadPropose
    } else {
        AccessLevel::Read
    };
    Actor::agent(&agent.to_string(), level).map_err(internal)
}
