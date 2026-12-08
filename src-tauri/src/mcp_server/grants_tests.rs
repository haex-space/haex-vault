use std::sync::Arc;

use async_trait::async_trait;
use serde_json::json;
use uuid::Uuid;

use super::grants::{
    check, check_extension_tool, default_rights, extension_offers, offers, validate, BrowserRights,
    DataRights, InvalidRights, OperateLevel, PasswordLevel, PasswordRights, Reach, Rights,
    SiteGrant, SiteLevel, OPERATE_SCOPES,
};
use crate::agent_browser::sites::Site;
use crate::chat::tools::action_tool::AgentActionDef;
use crate::chat::tools::ask_user::AskUserTool;
use crate::chat::tools::Tool;
use crate::extensions::agent_tools::defs::ExtensionToolDef;
use crate::extensions::agent_tools::slot::McpLink;
use crate::extensions::agent_tools::tool::{ExtensionTool, Links};
use crate::extensions::bridge::frames::FrameSession;
use crate::extensions::bundle::{ManifestTool, ToolEffect};
use crate::files::access::{AgentGrants, DeviceGrant, FolderGrant, Locality, StorageGrant};
use crate::files::permissions::AgentFileStatus;

#[path = "grants_browser_tools_tests.rs"]
mod browser_tools;
#[path = "grants_extension_and_data_tools_tests.rs"]
mod extension_and_data_tools;
#[path = "grants_scope_levels_tests.rs"]
mod scope_levels;

fn action(id: &str, scope: &str, effect: &str, builtin: bool) -> AgentActionDef {
    serde_json::from_value(json!({
        "toolName": id.replace('.', "_"),
        "actionId": id,
        "description": "d",
        "inputSchema": { "type": "object" },
        "effect": effect,
        "scope": scope,
        "builtinAgentCallable": builtin,
    }))
    .expect("definition")
}

/// One read, one write and one destructive action per scope of "haex-vault bedienen".
fn catalog() -> Vec<AgentActionDef> {
    let mut all = Vec::new();
    for scope in OPERATE_SCOPES {
        all.push(action(&format!("{scope}.read"), scope, "read", true));
        all.push(action(&format!("{scope}.write"), scope, "write", true));
        all.push(action(
            &format!("{scope}.destroy"),
            scope,
            "destructive",
            true,
        ));
    }
    all
}

fn names(offered: Vec<&AgentActionDef>) -> Vec<String> {
    offered.iter().map(|def| def.action_id.clone()).collect()
}

fn only(scope: &str, level: OperateLevel) -> Rights {
    Rights {
        operate: [(scope.to_owned(), level)].into_iter().collect(),
        browser: None,
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// The group `browser` (spec 065 T007)
// ---------------------------------------------------------------------------

fn browser(sites: &[(&str, SiteLevel)]) -> BrowserRights {
    BrowserRights {
        user_browser: false,
        sites: sites
            .iter()
            .map(|(site, level)| {
                (
                    Site::parse(site).expect("site"),
                    SiteGrant {
                        level: *level,
                        fill_remembered: false,
                    },
                )
            })
            .collect(),
        ..Default::default()
    }
}

struct NoFrame;

#[async_trait]
impl Links for NoFrame {
    async fn open(&self, _: Uuid) -> Result<(Arc<FrameSession>, Arc<McpLink>), String> {
        Err("none".to_owned())
    }
}

fn extension_tool(extension_id: Uuid, model_name: &str) -> Arc<dyn Tool> {
    let def = ExtensionToolDef {
        extension_id,
        extension_title: "Mail".to_owned(),
        extension_description: None,
        tool: ManifestTool {
            name: "count".to_owned(),
            title_de: "Zählen".to_owned(),
            title_en: "Count".to_owned(),
            description: "Counts".to_owned(),
            input_schema: json!({ "type": "object" }),
            effect: ToolEffect::Read,
            examples_de: vec![],
            examples_en: vec![],
            supported: true,
        },
        model_name: model_name.to_owned(),
        always_ask: false,
        dev: false,
        namesake_key: None,
    };
    Arc::new(ExtensionTool::new(def, Arc::new(NoFrame)))
}

fn native_action(id: &str, scope: &str, effect: &str) -> AgentActionDef {
    serde_json::from_value(json!({
        "toolName": id.replace('.', "_"),
        "actionId": id,
        "description": "d",
        "inputSchema": { "type": "object" },
        "effect": effect,
        "scope": scope,
        "runner": "native",
    }))
    .expect("definition")
}
