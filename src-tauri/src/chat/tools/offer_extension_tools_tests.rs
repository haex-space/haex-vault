//! How extension tools are added to the first offer, kept after a search and replaced by the next one.

use super::*;

/// Spec 018 R6: the first step offers the core and at most three extension tools that fit the
/// message, at most 14 tools; a message they do not fit adds none.
#[test]
fn the_first_offer_adds_only_extension_tools_that_fit_the_message() {
    use super::super::availability::ToolAvailability;
    use super::super::offer::first_offer;

    let (registry, _) = registry_with_extension_tools();
    let offer = first_offer(
        ToolAvailability::Offered,
        &registry,
        "Wie viele ungelesene Mails habe ich?",
    );
    let names = offered(&offer);
    assert_eq!(names.iter().filter(|n| n.starts_with("x_")).count(), 3);
    assert!(offer.len() <= 14, "{names:?}");

    let offer = first_offer(ToolAvailability::Offered, &registry, "Hallo!");
    assert!(offered(&offer).iter().all(|n| !n.starts_with("x_")));
    assert_eq!(core_offer(&registry).len(), offer.len());
}

/// Spec 018 FR-017: a model that cannot use tools and a delegate turn get no extension tools.
#[test]
fn no_extension_tools_for_a_model_without_tools_or_a_delegate() {
    use super::super::availability::ToolAvailability;
    use super::super::offer::first_offer;

    let (registry, _) = registry_with_extension_tools();
    for availability in [ToolAvailability::Unsupported, ToolAvailability::Delegate] {
        let offer = first_offer(
            availability,
            &registry,
            "Wie viele ungelesene Mails habe ich?",
        );
        assert!(offer.is_empty(), "{availability:?}");
    }
}

/// The matched tools stay for every step; after a search at most `MAX_ACTION_OFFER` tools are offered.
#[test]
fn matched_extension_tools_stay_after_a_search() {
    use super::super::availability::ToolAvailability;
    use super::super::offer::first_offer;

    let (registry, defs) = registry_with_extension_tools();
    let mut offer = first_offer(
        ToolAvailability::Offered,
        &registry,
        "Wie viele ungelesene Mails habe ich?",
    );
    let found: Vec<ToolSpec> = defs
        .iter()
        .filter(|def| !def.core)
        .map(|def| ToolSpec {
            name: def.tool_name.clone(),
            description: def.description.clone(),
            input_schema: def.input_schema.clone(),
        })
        .collect();
    let scope = ExtensionScope {
        names: (0..5).map(|i| format!("x_mail_tool{i}")).collect(),
        pinned: offer.iter().map(|tool| tool.name.clone()).collect(),
    };
    extend_offer(&mut offer, &found, &defs, &scope);
    let names = offered(&offer);
    assert_eq!(names.iter().filter(|n| n.starts_with("x_")).count(), 3);
    assert!(
        offer.len() <= MAX_ACTION_OFFER,
        "{} tools: {names:?}",
        offer.len()
    );
}

#[test]
fn retained_called_tools_share_the_search_offer_limit_with_new_hits() {
    let core: Vec<_> = (0..11)
        .map(|index| def(&format!("core.action{index}"), "Core action", true))
        .collect();
    // Core, search and `ask_user` plus the called tools fill the offer to its limit.
    let called: Vec<_> = (0..MAX_ACTION_OFFER - 13)
        .map(|index| def(&format!("settings.called{index}"), "Called action", false))
        .collect();
    let hits: Vec<_> = (0..MAX_SEARCH_RESULTS)
        .map(|index| def(&format!("settings.hit{index}"), "Found action", false))
        .collect();
    let defs: Vec<_> = core.iter().chain(&called).chain(&hits).cloned().collect();
    let mut offer: Vec<_> = core.iter().map(|action| spec(&action.tool_name)).collect();
    offer.extend([spec("find_actions"), spec("ask_user")]);
    offer.extend(called.iter().map(|action| spec(&action.tool_name)));
    assert_eq!(offer.len(), MAX_ACTION_OFFER);

    let scope = ExtensionScope {
        names: called
            .iter()
            .chain(&hits)
            .map(|action| action.tool_name.clone())
            .collect(),
        pinned: called
            .iter()
            .map(|action| action.tool_name.clone())
            .collect(),
    };
    let found: Vec<_> = hits.iter().map(|action| spec(&action.tool_name)).collect();
    extend_offer(&mut offer, &found, &defs, &scope);

    assert_eq!(offer.len(), MAX_ACTION_OFFER);
    assert!(called
        .iter()
        .all(|action| offered(&offer).contains(&action.tool_name.as_str())));
    assert!(hits
        .iter()
        .all(|action| !offered(&offer).contains(&action.tool_name.as_str())));
}

pub(super) fn spec(name: &str) -> ToolSpec {
    ToolSpec {
        name: name.to_owned(),
        description: String::new(),
        input_schema: json!({ "type": "object" }),
    }
}

/// Spec 018 R7: a search may add extension tools; the next search replaces those, and the ones
/// the first step offered stay.
#[test]
fn a_search_adds_extension_tools_and_the_next_one_replaces_them() {
    let core = def("wm.apps.list", "List apps", true);
    let defs = vec![core.clone()];
    let scope = ExtensionScope {
        names: ["x_mail_count", "x_mail_search", "x_notes_find"]
            .map(str::to_owned)
            .into(),
        pinned: [core.tool_name.clone(), "x_mail_count".to_owned()].into(),
    };
    let mut offer = vec![spec(&core.tool_name), spec("x_mail_count")];

    extend_offer(
        &mut offer,
        &[spec("x_mail_search"), spec("x_unknown")],
        &defs,
        &scope,
    );
    assert_eq!(
        offered(&offer),
        [core.tool_name.as_str(), "x_mail_count", "x_mail_search"]
    );

    extend_offer(&mut offer, &[spec("x_notes_find")], &defs, &scope);
    assert_eq!(
        offered(&offer),
        [core.tool_name.as_str(), "x_mail_count", "x_notes_find"]
    );
}

/// Spec 018 R7: `find_actions` finds extension tools by their texts, examples included, with the
/// same result form as actions.
#[tokio::test]
async fn the_search_finds_extension_tools_by_their_examples() {
    let defs = vec![def("settings.get", "Read settings", false)];
    let registry = Arc::new(std::sync::Mutex::new(ToolRegistry::new()));
    registry.lock().unwrap().register(Arc::new(ExtensionLike {
        name: "x_mail_count_unread".to_owned(),
        texts: vec!["Wie viele ungelesene Mails habe ich?".to_owned()],
    }));
    let search = FindActionsTool::with_extensions(defs, &registry);

    let result = search
        .execute(
            json!({ "query": "ungelesene Mails" }),
            CancellationToken::new(),
        )
        .await;
    let found = found_tools(&result.content).expect("a search result");
    assert_eq!(offered(&found), ["x_mail_count_unread"]);
    assert_eq!(found[0].description, "an extension's tool");

    let result = search
        .execute(json!({ "query": "settings" }), CancellationToken::new())
        .await;
    assert_eq!(
        offered(&found_tools(&result.content).unwrap()),
        ["settings_get"]
    );
}
