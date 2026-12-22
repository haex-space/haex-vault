//! What the first step of a turn offers the model: its tools after routing and the agent profile,
//! the memory's block, and the overview of the extensions the system prompt names.

use uuid::Uuid;

use crate::adapters::types::ToolSpec;
use crate::chat::session::{ActiveSession, ChatState};
use crate::chat::tools::availability::ToolAvailability;
use crate::chat::tools::extension_offer::extensions_overview;
use crate::chat::tools::offer::earlier_user_messages;
use crate::chat::tools::route::{first_step_offer_in, last_turn_tools, RouteCall};
use crate::locks::lock_or_recover;
use crate::mcp_server::grants::Rights;
use crate::mcp_server::memory_rights::MemoryLevel;
use crate::model_capabilities::ModelCapabilities;
use crate::storage::chat_messages::{ChatMessage as StoredMessage, MessageRole};
use crate::storage::providers::ProviderKind;
use crate::vault_gate::VaultDb;

/// The offer of a turn's first step, and what the rest of the turn needs to know of it.
pub(super) struct FirstStepOffer {
    pub(super) tool_availability: ToolAvailability,
    pub(super) routes: bool,
    pub(super) memory_level: MemoryLevel,
    pub(super) memory_block: Option<String>,
    pub(super) tools: Vec<ToolSpec>,
    pub(super) extensions_overview: Option<String>,
}

/// The first step's offer for `content`, the user message `user_message_id` of the conversation
/// `thread_id` after `history`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn first_step_offer(
    chat: &ChatState,
    db: &VaultDb,
    session: &ActiveSession,
    model_capabilities: Option<&ModelCapabilities>,
    request_model_id: &str,
    history: &[StoredMessage],
    user_message_id: Uuid,
    content: &str,
    thread_id: Uuid,
) -> FirstStepOffer {
    // Tools only for a model that can use them; a delegate runs its own agent (spec 032 R14).
    let tool_availability = ToolAvailability::of(session.provider_kind, model_capabilities);
    // Spec 082: a routing call names the request's domains; the first step offers their tools.
    let call = RouteCall::of(session, request_model_id);
    // Spec 087: only a turn with a routing call (a local model) gets the routed instruction.
    let routes = call.is_some();
    // Spec 018, amendment 2026-11-09: the whole conversation counts for the offer, not only the
    // last message, so a follow-up keeps the tools its topic needs.
    let earlier = {
        let users: Vec<&str> = history
            .iter()
            .filter(|message| {
                matches!(message.role, MessageRole::User) && message.id != user_message_id
            })
            .map(|message| message.content.as_str())
            .chain(std::iter::once(content))
            .collect();
        earlier_user_messages(&users)
    };
    // The domains the last turn used stay offered, so a follow-up keeps its topic's tools.
    let used_tools = last_turn_tools(history, user_message_id);
    let (tools, routed) = first_step_offer_in(
        tool_availability,
        &chat.tool_registry,
        call.as_ref(),
        &earlier,
        &used_tools,
        content,
    )
    .await;
    // Spec 083: the agent profile of the model decides which tools the first step offers, and
    // which extensions the system prompt names (spec 018, amendment 2026-11-09).
    let rights = if session.provider_kind == ProviderKind::CliDelegate {
        Rights::default()
    } else {
        crate::chat::tools::profile_gate::rights_of_session(db, session).await
    };
    let memory_level = if session.provider_kind == ProviderKind::CliDelegate {
        crate::agent_memory::turn::delegate_level(db, &session.model_id).await
    } else {
        rights.memory
    };
    let memory_block =
        crate::agent_memory::turn::block_for_session(db, session, thread_id, memory_level).await;
    let (tools, extensions_overview) = {
        let mut tools = tools;
        let mut overview = None;
        if !tools.is_empty() {
            let registry = lock_or_recover(&chat.tool_registry);
            // Spec 097: a turn that gets the memory's block gets the tools it names.
            if memory_block.is_some() {
                crate::agent_memory::turn::offer_with_block(&registry, &mut tools, memory_level);
            }
            crate::chat::tools::profile_gate::retain_permitted(&rights, &registry, &mut tools);
            // Spec 065 FR-063: a model that is shown no pictures works with element numbers.
            let accepts_images = crate::chat::turn::images::accepts_images(model_capabilities);
            crate::chat::turn::images::retain_usable(&mut tools, accepts_images);
            overview = extensions_overview(&crate::chat::tools::profile_gate::permitted_summaries(
                &rights, &registry,
            ));
            // Operator 2026-11-25: a turn that does not route learns the names of the tools a
            // search adds, those its profile lets it use.
            if !routes {
                overview = crate::chat::tools::tool_names::with_names(
                    overview,
                    &registry,
                    &rights,
                    memory_level,
                    accepts_images,
                );
            }
        }
        (tools, overview)
    };
    log::info!(
        "chat: the first step offers {} tools after profile filtering ({} routed domains, {} kept from the last turn {:?}, routing ran: {})",
        tools.len(),
        routed.keys.len(),
        routed.kept.len(),
        routed.kept,
        routed.ms.is_some()
    );
    FirstStepOffer {
        tool_availability,
        routes,
        memory_level,
        memory_block,
        tools,
        extensions_overview,
    }
}
