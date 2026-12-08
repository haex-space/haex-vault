use serde_json::json;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

use super::action_bridge::ActionBridge;
use super::action_tool::ActionTool;
use super::action_tool::AgentActionDef;
use super::ask_user::AskUserTool;
use super::find_actions::FindActionsTool;
use super::offer::{
    core_offer, earlier_user_messages, extend_offer, found_tools, page_tools_after, search_actions,
    ExtensionScope, MAX_ACTION_OFFER, MAX_SEARCH_RESULTS, PAGE_TOOLS,
};
use super::{Tool, ToolRegistry};
use crate::adapters::types::ToolSpec;

#[path = "offer_conversation_history_tests.rs"]
mod conversation_history;
#[path = "offer_core_offer_tests.rs"]
mod core_offer;
#[path = "offer_extension_tools_tests.rs"]
mod extension_tools;
#[path = "offer_page_tools_tests.rs"]
mod page_tools;
#[path = "offer_search_tests.rs"]
mod search;

use extension_tools::spec;

fn def(id: &str, description: &str, core: bool) -> AgentActionDef {
    serde_json::from_value(json!({
        "toolName": id.replace('.', "_"),
        "actionId": id,
        "description": description,
        "inputSchema": { "type": "object" },
        "effect": "read",
        "core": core,
        "titles": { "de": "", "en": "" },
    }))
    .expect("test action definition")
}

/// An extension's tool as the offer sees it (spec 018): source `haextension` and its texts.
struct ExtensionLike {
    name: String,
    texts: Vec<String>,
}

#[async_trait::async_trait]
impl Tool for ExtensionLike {
    fn name(&self) -> &str {
        &self.name
    }
    fn description(&self) -> &str {
        "an extension's tool"
    }
    fn source(&self) -> &'static str {
        super::extension_offer::EXTENSION_SOURCE
    }
    fn input_schema(&self) -> serde_json::Value {
        json!({ "type": "object" })
    }
    fn risk_class(&self) -> super::RiskClass {
        super::RiskClass::Safe
    }
    fn match_entry(&self) -> Option<super::extension_offer::MatchEntry> {
        Some(super::extension_offer::MatchEntry {
            tool_name: self.name.clone(),
            extension_title: "Mail".to_owned(),
            texts: self.texts.clone(),
        })
    }
    async fn execute(&self, _: serde_json::Value, _: CancellationToken) -> super::ToolResult {
        super::ToolResult::ok("")
    }
}

/// Nine core actions, search, `ask_user` and five extension tools that all fit "ungelesene Mails".
fn registry_with_extension_tools() -> (ToolRegistry, Vec<AgentActionDef>) {
    let bridge = ActionBridge::default();
    let mut defs: Vec<AgentActionDef> = (0..9)
        .map(|i| def(&format!("core.action{i}"), "Core", true))
        .collect();
    defs.extend((0..8).map(|i| def(&format!("more.action{i}"), "More", false)));
    let mut registry = ToolRegistry::new();
    for def in &defs {
        registry.register(Arc::new(ActionTool::new(def.clone(), bridge.clone())));
    }
    registry.register(Arc::new(FindActionsTool::new(defs.clone())));
    registry.register(Arc::new(AskUserTool));
    for i in 0..5 {
        registry.register(Arc::new(ExtensionLike {
            name: format!("x_mail_tool{i}"),
            texts: vec![format!("Ungelesene Mails zählen {i}")],
        }));
    }
    (registry, defs)
}

fn offered(offer: &[ToolSpec]) -> Vec<&str> {
    offer.iter().map(|tool| tool.name.as_str()).collect()
}

/// A registry with the browser tools of a page: the two openers are core, the rest is not.
fn browser_registry() -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    for (name, core) in [("browser_open", true), ("browser_search", true)]
        .into_iter()
        .chain(PAGE_TOOLS.into_iter().map(|name| (name, false)))
        .chain([("browser_download", false)])
    {
        registry.register(Arc::new(ActionTool::new(
            def(
                &name.replacen('_', ".", 1).replace('_', "."),
                "browser",
                core,
            ),
            ActionBridge::default(),
        )));
    }
    registry
}

fn tool_names(tools: &[ToolSpec]) -> Vec<&str> {
    tools.iter().map(|tool| tool.name.as_str()).collect()
}
