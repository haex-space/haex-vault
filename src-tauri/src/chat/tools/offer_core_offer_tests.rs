//! How the core offer is extended, which tools stay hidden and that ask_user is always offered.

use super::*;

#[test]
fn extend_offer_replaces_non_core_actions_and_preserves_other_tools() {
    let core = def("wm.apps.list", "List apps", true);
    let first = def("settings.get", "Read settings", false);
    let second = def("settings.models.list", "List models", false);
    let defs = vec![core.clone(), first.clone(), second.clone()];
    let mut offer = vec![
        ToolSpec {
            name: "run_command".into(),
            description: "shell".into(),
            input_schema: json!({ "type": "object" }),
        },
        ToolSpec {
            name: core.tool_name.clone(),
            description: core.description.clone(),
            input_schema: core.input_schema.clone(),
        },
        ToolSpec {
            name: first.tool_name.clone(),
            description: first.description.clone(),
            input_schema: first.input_schema.clone(),
        },
    ];
    let found = vec![
        ToolSpec {
            name: second.tool_name.clone(),
            description: second.description.clone(),
            input_schema: second.input_schema.clone(),
        },
        ToolSpec {
            name: core.tool_name.clone(),
            description: "duplicate core".into(),
            input_schema: json!({}),
        },
    ];

    extend_offer(&mut offer, &found, &defs, &ExtensionScope::default());
    assert_eq!(
        offer
            .iter()
            .map(|tool| tool.name.as_str())
            .collect::<Vec<_>>(),
        ["run_command", "wm_apps_list", "settings_models_list",]
    );
}

#[test]
fn found_tools_only_accepts_the_search_result_shape() {
    let found = found_tools(
        &json!({
            "actions": [{
                "tool": "settings_get",
                "description": "Read settings",
                "inputSchema": { "type": "object" }
            }]
        })
        .to_string(),
    );
    assert_eq!(
        found.as_ref().expect("valid result")[0].name,
        "settings_get"
    );
    assert!(found_tools("not json").is_none());
    assert!(found_tools("{}").is_none());
}

#[test]
fn core_offer_keeps_non_core_actions_hidden_but_offers_the_search_tool() {
    let core = def("wm.apps.list", "List apps", true);
    let hidden = def("settings.get", "Read settings", false);
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(ActionTool::new(
        core.clone(),
        ActionBridge::default(),
    )));
    registry.register(Arc::new(ActionTool::new(hidden, ActionBridge::default())));
    registry.register(Arc::new(FindActionsTool::new(vec![core])));

    let names = core_offer(&registry)
        .into_iter()
        .map(|tool| tool.name)
        .collect::<Vec<_>>();
    assert_eq!(names, ["wm_apps_list", "find_actions"]);
}

#[test]
fn core_offer_always_offers_ask_user() {
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(ActionTool::new(
        def("settings.get", "Read settings", false),
        ActionBridge::default(),
    )));
    registry.register(Arc::new(AskUserTool));

    let names = core_offer(&registry)
        .into_iter()
        .map(|tool| tool.name)
        .collect::<Vec<_>>();
    assert_eq!(names, ["ask_user"]);
}
