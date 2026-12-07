//! How the browser tools of a page are added once a page was opened and kept beside a search.

use super::*;

#[test]
fn the_tools_for_a_page_come_once_a_page_was_opened() {
    let registry = browser_registry();
    let mut offer = core_offer(&registry);
    assert_eq!(tool_names(&offer), ["browser_open", "browser_search"]);

    let added = page_tools_after(&registry, &mut offer, &[("browser_open", false)]);

    assert_eq!(added, PAGE_TOOLS);
    let names = tool_names(&offer);
    for name in PAGE_TOOLS {
        assert!(names.contains(&name), "{name}");
    }
    assert!(
        !names.contains(&"browser_download"),
        "only what works on the page"
    );
}

#[test]
fn a_search_opens_a_page_too_and_a_second_round_adds_nothing() {
    let registry = browser_registry();
    let mut offer = core_offer(&registry);

    let first = page_tools_after(&registry, &mut offer, &[("browser_search", false)]);
    let again = page_tools_after(&registry, &mut offer, &[("browser_open", false)]);

    assert_eq!(first.len(), PAGE_TOOLS.len());
    assert!(again.is_empty());
    assert_eq!(offer.len(), 2 + PAGE_TOOLS.len(), "no duplicates");
}

#[test]
fn nothing_is_added_before_a_page_was_opened_or_when_opening_failed() {
    let registry = browser_registry();
    let mut offer = core_offer(&registry);

    for called in [
        vec![],
        vec![("browser_open", true)],
        vec![("settings_get", false)],
        vec![("browser_click", false)],
    ] {
        assert!(page_tools_after(&registry, &mut offer, &called).is_empty());
    }
    assert_eq!(offer.len(), 2);
}

#[test]
fn a_tool_the_registry_lacks_is_skipped() {
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(ActionTool::new(
        def("browser.click", "click", false),
        ActionBridge::default(),
    )));
    let mut offer = Vec::new();

    let added = page_tools_after(&registry, &mut offer, &[("browser_open", false)]);

    assert_eq!(added, ["browser_click"]);
}

#[test]
fn the_added_tools_survive_a_later_search_when_they_are_kept() {
    let registry = browser_registry();
    let mut offer = core_offer(&registry);
    let kept: std::collections::HashSet<String> =
        page_tools_after(&registry, &mut offer, &[("browser_open", false)])
            .into_iter()
            .collect();

    super::super::offer::widen_offer(&registry, &mut offer, &[], &kept);

    for name in PAGE_TOOLS {
        assert!(tool_names(&offer).contains(&name), "{name}");
    }
}

/// With a page open (its tools kept) a search still has its full page of hits.
#[test]
fn a_search_has_room_beside_the_kept_page_tools() {
    let core: Vec<_> = (0..11)
        .map(|index| def(&format!("core.action{index}"), "Core action", true))
        .collect();
    let page: Vec<_> = PAGE_TOOLS
        .iter()
        .map(|name| def(&name.replacen('_', ".", 1).replace('_', "."), "Page", false))
        .collect();
    let hits: Vec<_> = (0..MAX_SEARCH_RESULTS + 2)
        .map(|index| def(&format!("settings.hit{index}"), "Found action", false))
        .collect();
    let defs: Vec<_> = core.iter().chain(&page).chain(&hits).cloned().collect();
    let mut offer: Vec<_> = core.iter().map(|action| spec(&action.tool_name)).collect();
    // Core, search, `ask_user` and the command tool, then the page tools of an opened page.
    offer.extend([spec("find_actions"), spec("ask_user"), spec("run_command")]);
    offer.extend(page.iter().map(|action| spec(&action.tool_name)));
    let before = offer.len();
    let scope = ExtensionScope {
        names: page
            .iter()
            .chain(&hits)
            .map(|d| d.tool_name.clone())
            .collect(),
        pinned: page.iter().map(|d| d.tool_name.clone()).collect(),
    };
    let found: Vec<_> = hits.iter().map(|action| spec(&action.tool_name)).collect();

    extend_offer(&mut offer, &found, &defs, &scope);

    assert_eq!(offer.len(), before + MAX_SEARCH_RESULTS);
    assert!(offer.len() <= MAX_ACTION_OFFER);
}
