use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::agent_log::Outcome;
use super::extension_tools::result as extension_result;
use crate::chat::tools::action_bridge::ACTION_FAILED_MESSAGE;
use crate::chat::tools::{Tool, ToolResult};
use crate::extensions::agent_tools::defs::ExtensionToolDef;
use crate::extensions::agent_tools::slot::McpLink;
use crate::extensions::agent_tools::tool::{ExtensionTool, Links};
use crate::extensions::bridge::frames::FrameSession;
use crate::extensions::bundle::{ManifestTool, ToolEffect};

struct NoFrame;

#[async_trait]
impl Links for NoFrame {
    async fn open(&self, _: Uuid) -> Result<(Arc<FrameSession>, Arc<McpLink>), String> {
        Err("no frame of the extension could start".to_owned())
    }
}

fn structured(result: &rmcp::model::CallToolResult) -> Value {
    result.structured_content.clone().unwrap_or(Value::Null)
}

/// Contract "unavailable": haex-vault could not reach the extension.
#[tokio::test]
async fn an_extension_that_cannot_be_reached_is_unavailable() {
    let def = ExtensionToolDef {
        extension_id: Uuid::from_u128(1),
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
        model_name: "x_mail_count".to_owned(),
        always_ask: false,
        dev: false,
        namesake_key: None,
    };
    let tool = ExtensionTool::new(def, Arc::new(NoFrame));
    let (result, outcome) =
        extension_result(tool.execute(json!({}), CancellationToken::new()).await);
    assert_eq!(outcome, Outcome::Unavailable);
    assert_eq!(structured(&result)["code"], "unavailable");
}

#[test]
fn the_data_of_the_extension_comes_back_as_it_is() {
    let answer = json!({ "extension": "Mail", "data": "3 new" });
    let (result, outcome) = extension_result(ToolResult::ok(answer.to_string()));
    assert_eq!(outcome, Outcome::Ok);
    assert_eq!(result.is_error, Some(false));
    assert_eq!(structured(&result), answer);
}

/// An error the extension answered keeps its data; a failure inside haex-vault says nothing internal.
#[test]
fn an_error_keeps_the_extension_s_data_but_never_haex_s_internals() {
    let (own, outcome) = extension_result(ToolResult::error(
        json!({ "extension": "Mail", "data": "no inbox" }).to_string(),
    ));
    assert_eq!(outcome, Outcome::Error);
    assert_eq!(
        structured(&own),
        json!({
            "code": "failed",
            "message": ACTION_FAILED_MESSAGE,
            "extension": "Mail",
            "data": "no inbox",
        })
    );

    let (internal, _) = extension_result(ToolResult::error(
        json!({ "extension": "Mail", "error": "call_failed", "message": "pipe /run/x closed" })
            .to_string(),
    ));
    assert_eq!(
        structured(&internal),
        json!({ "code": "failed", "message": ACTION_FAILED_MESSAGE })
    );
}

#[test]
fn the_chat_mode_binds_delegates_but_not_external_agents() {
    use super::registry::AgentKind;
    assert!(!super::dispatch::chat_mode_binds(AgentKind::External));
    assert!(super::dispatch::chat_mode_binds(
        AgentKind::ClaudeCodeDelegate
    ));
    assert!(super::dispatch::chat_mode_binds(AgentKind::CodexDelegate));
}

#[test]
fn an_external_agent_reading_runs_without_a_question_in_a_chat_set_to_manual() {
    use crate::chat::tools::permission::{decide_for_tool, Decision, PermissionMode};
    use crate::chat::tools::RiskClass;
    // The chat's own verdict for a read in Manual is to ask, but it is not consulted for an
    // external agent, so the agent's verdict (Auto: a read runs) stands.
    assert_eq!(
        decide_for_tool(PermissionMode::Manual, RiskClass::Safe, false),
        Decision::Ask
    );
    assert_eq!(
        super::dispatch::combine(Decision::Allow, None),
        Decision::Allow
    );
    // A delegate keeps the stricter of the two.
    assert_eq!(
        super::dispatch::combine(Decision::Allow, Some(Decision::Ask)),
        Decision::Ask
    );
    assert_eq!(
        super::dispatch::combine(Decision::Ask, Some(Decision::Allow)),
        Decision::Ask
    );
    assert_eq!(
        super::dispatch::combine(Decision::Allow, Some(Decision::Deny)),
        Decision::Deny
    );
    assert_eq!(
        super::dispatch::combine(Decision::Ask, Some(Decision::Deny)),
        Decision::Deny
    );
    // An external agent's own refusal and question still count.
    assert_eq!(
        super::dispatch::combine(Decision::Deny, None),
        Decision::Deny
    );
    assert_eq!(super::dispatch::combine(Decision::Ask, None), Decision::Ask);
}

#[test]
fn a_native_executor_gets_the_stricter_of_the_agent_s_and_the_chat_s_mode() {
    use super::dispatch::stricter_mode;
    use crate::chat::tools::permission::PermissionMode::{Auto, Manual, Plan};
    // An external agent is not bound by the chat.
    assert_eq!(stricter_mode(Auto, None), Auto);
    assert_eq!(stricter_mode(Manual, None), Manual);
    assert_eq!(stricter_mode(Plan, None), Plan);
    // A delegate keeps the tighter one, whichever side tightened it.
    assert_eq!(stricter_mode(Auto, Some(Manual)), Manual);
    assert_eq!(stricter_mode(Manual, Some(Auto)), Manual);
    assert_eq!(stricter_mode(Auto, Some(Plan)), Plan);
    assert_eq!(stricter_mode(Plan, Some(Auto)), Plan);
    assert_eq!(stricter_mode(Plan, Some(Manual)), Manual);
    assert_eq!(stricter_mode(Auto, Some(Auto)), Auto);
}
