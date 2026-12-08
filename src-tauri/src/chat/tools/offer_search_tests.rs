//! How the action search ranks, paginates and matches words, singular and plural forms and umlauts.

use super::*;

#[test]
fn search_ranks_word_hits_and_paginates_stably() {
    let defs = vec![
        def("settings.models.list", "List models", false),
        def("wm.apps.list", "List apps", true),
        def("settings.get", "Read all settings", true),
    ];

    let (page, next) = search_actions(&defs, Some("settings"), None, 2);
    assert_eq!(
        page.iter()
            .map(|action| action.action_id.as_str())
            .collect::<Vec<_>>(),
        ["settings.get", "settings.models.list"]
    );
    assert_eq!(next, None);

    let (page, next) = search_actions(&defs, None, None, 2);
    assert_eq!(page.len(), 2);
    assert_eq!(next.as_deref(), Some("2"));
    let (page, next) = search_actions(&defs, None, next.as_deref(), 2);
    assert_eq!(page.len(), 1);
    assert_eq!(next, None);
}

#[tokio::test]
async fn find_actions_returns_bounded_search_results() {
    let defs = (0..MAX_SEARCH_RESULTS + 2)
        .map(|index| def(&format!("settings.item{index}"), "Settings item", false))
        .collect();
    let tool = FindActionsTool::new(defs);
    let result = tool
        .execute(
            json!({ "query": "settings", "limit": 99 }),
            CancellationToken::new(),
        )
        .await;
    assert!(!result.is_error);
    let value: serde_json::Value = serde_json::from_str(&result.content).expect("JSON result");
    assert_eq!(
        value["actions"].as_array().expect("actions").len(),
        MAX_SEARCH_RESULTS
    );
    assert_eq!(value["nextCursor"], MAX_SEARCH_RESULTS.to_string());
}

#[test]
fn search_matches_singular_and_plural_of_a_word() {
    let defs = vec![
        def(
            "wm.apps.list",
            "List the installed apps and extensions (Erweiterungen)",
            false,
        ),
        def("settings.get", "Read all settings", false),
    ];

    for query in ["extension", "extensions", "Erweiterung", "Erweiterungen"] {
        let (page, _) = search_actions(&defs, Some(query), None, 5);
        let ids = page
            .iter()
            .map(|action| action.action_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, ["wm.apps.list"], "query {query}");
    }

    // Below five letters a word only matches whole words.
    let (page, _) = search_actions(&defs, Some("set"), None, 5);
    assert!(page.is_empty());
}

#[test]
fn search_keeps_a_word_with_umlauts_whole() {
    let defs = vec![
        def("window.resize", "Größe ändern", false),
        def("entries.count", "Einträge zählen", false),
    ];
    let ids = |query| {
        search_actions(&defs, Some(query), None, 5)
            .0
            .iter()
            .map(|action| action.action_id.clone())
            .collect::<Vec<_>>()
    };

    assert!(ids("Grüße senden").is_empty());
    assert_eq!(ids("Einträge"), ["entries.count"]);
    // "Büch" is four letters but five bytes, so it does not match "Bücher" as a prefix.
    assert!(
        search_actions(&[def("books.list", "Bücher", false)], Some("Büch"), None, 5)
            .0
            .is_empty()
    );
}

#[tokio::test]
async fn find_actions_hint_says_a_miss_is_about_actions_not_data() {
    let tool = FindActionsTool::new(vec![def("settings.get", "Read all settings", false)]);
    let result = tool
        .execute(
            json!({ "query": "erweiterungen" }),
            CancellationToken::new(),
        )
        .await;
    let value: serde_json::Value = serde_json::from_str(&result.content).expect("JSON result");
    let hint = value["hint"].as_str().expect("hint");
    assert!(hint.contains("not about the user's data"), "{hint}");
    // A second miss ends the search: no paging through the whole catalog (spec 078).
    assert!(hint.contains("tell the user so"), "{hint}");
    assert!(!hint.contains("omit query"), "{hint}");
}

#[test]
fn search_finds_the_app_list_for_questions_about_extensions() {
    let defs = crate::chat::eval::embedded_tools();
    for query in [
        "erweiterungen",
        "Erweiterung",
        "installierte Erweiterungen",
        "Erweiterungen auflisten",
        "extensions",
        "installed extensions",
        "list extensions",
        "installed apps",
    ] {
        let (page, _) = search_actions(&defs, Some(query), None, 5);
        let ids = page
            .iter()
            .map(|action| action.action_id.as_str())
            .collect::<Vec<_>>();
        assert!(
            ids.contains(&"wm.apps.list"),
            "query {query:?} found {ids:?}"
        );
    }
}
