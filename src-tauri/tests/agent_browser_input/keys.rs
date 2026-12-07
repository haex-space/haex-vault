//! Keyboard input under the rules of a click, and how each permission mode treats it.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn keys_work_under_the_rules_of_a_click() {
    let Some(scene) = scene_with(true, SiteLevel::Operate).await else {
        return;
    };
    let page = open(&scene, "/keys.html").await;
    let note = element(&page, "Notiz")["n"].clone();

    // A key goes to the element named, and the result says where it went.
    let typed = press(&scene, json!({ "tab": "t1", "key": "a", "element": note }))
        .await
        .expect("a key");
    assert_eq!(element(&typed, "Notiz")["value"], "a");
    assert_eq!(content(&typed)["focus"]["name"], "Notiz");
    assert!(
        typed.result.get("focus").is_none(),
        "nothing of the page outside its content"
    );
    assert!(text(&typed).contains("a;"), "{}", text(&typed));

    // Select all is allowed and arrives as a shortcut.
    let chord = press(
        &scene,
        json!({ "tab": "t1", "key": "a", "modifiers": ["ctrl"] }),
    )
    .await
    .expect("select all");
    assert!(text(&chord).contains("a+ctrl;"), "{}", text(&chord));

    // Keys that act on the clipboard, the browser or a window are refused before the page sees them.
    for (key, modifiers) in [
        ("v", json!(["ctrl"])),
        ("c", json!(["ctrl"])),
        ("t", json!(["ctrl"])),
        ("n", json!(["ctrl"])),
        ("w", json!(["ctrl"])),
        ("ArrowLeft", json!(["alt"])),
        ("F12", json!([])),
        ("F5", json!([])),
    ] {
        let refused = press(
            &scene,
            json!({ "tab": "t1", "key": key, "modifiers": modifiers }),
        )
        .await
        .expect_err(key);
        assert_eq!(refused, "key_not_allowed", "{key} {modifiers}");
    }
    let tabs = scene.auto("browser.tabs.list", json!({})).await.unwrap();
    assert_eq!(
        content(&tabs)["tabs"].as_array().unwrap().len(),
        1,
        "no tab was opened"
    );
    let after = scene
        .auto("browser.page.read", json!({ "tab": "t1" }))
        .await
        .unwrap();
    for never in ["v+ctrl", "c+ctrl", "F12", "F5"] {
        assert!(!text(&after).contains(never), "{never}: {}", text(&after));
    }

    // A count presses more than once; one count over twenty is invalid.
    let page = open(&scene, "/keys.html").await;
    let moved = press(
        &scene,
        json!({ "tab": "t1", "key": "ArrowRight", "count": 3 }),
    )
    .await
    .expect("a key three times");
    assert!(text(&moved).contains("x=3"), "{}", text(&moved));
    assert_eq!(content(&moved)["focus"]["name"], "Feld");
    let too_many = press(
        &scene,
        json!({ "tab": "t1", "key": "ArrowRight", "count": 21 }),
    )
    .await
    .expect_err("too many");
    assert_eq!(too_many, "invalid_input");

    // Typing as keys: one key event per character, for pages that listen to keydown.
    let note = element(&page, "Notiz")["n"].clone();
    let keyed = scene
        .auto(
            "browser.type",
            json!({ "tab": "t1", "element": note, "text": "Hallo", "mode": "keys" }),
        )
        .await
        .expect("typed as keys");
    assert_eq!(element(&keyed, "Notiz")["value"], "Hallo");
    assert!(text(&keyed).contains("H;a;l;l;o;"), "{}", text(&keyed));
    let bad = scene
        .auto(
            "browser.type",
            json!({ "tab": "t1", "element": note, "text": "a\nb", "mode": "keys" }),
        )
        .await
        .expect_err("a line break");
    assert_eq!(bad.code, "invalid_input");

    // Enter in a search field sends no personal data: it asks nothing in Auto.
    let query = element(&page, "Suche")["n"].clone();
    press(
        &scene,
        json!({ "tab": "t1", "key": "Enter", "element": query }),
    )
    .await
    .expect("Enter in a search field");
    assert!(scene.asked.lock().unwrap().is_empty());

    // Enter on a button that submits asks as a click on it does; declined, nothing is sent.
    let page = open(&scene, "/keys.html").await;
    let order = element(&page, "Bestellen")["n"].clone();
    let declined = press(
        &scene,
        json!({ "tab": "t1", "key": "Enter", "element": order }),
    )
    .await
    .expect_err("declined");
    assert_eq!(declined, "user_declined");
    let question = scene.asked.lock().unwrap().last().cloned().unwrap();
    assert_eq!(question.kind, BrowserPromptKind::Submit);
    assert_eq!(question.label.as_deref(), Some("Bestellen"));
    assert_eq!(scene.site.count("POST", "/send"), 0, "nothing was sent");

    // A repeated Enter is judged on the element it lands on: the first one only moves the focus to
    // the submit button, the second one would submit and asks.
    let page = open(&scene, "/keys.html").await;
    let next = element(&page, "Weiter")["n"].clone();
    let asked = scene.asked.lock().unwrap().len();
    let declined = press(
        &scene,
        json!({ "tab": "t1", "key": "Enter", "element": next, "count": 2 }),
    )
    .await
    .expect_err("the second Enter asks");
    assert_eq!(declined, "user_declined");
    let questions = scene.asked.lock().unwrap().clone();
    assert_eq!(questions.len(), asked + 1);
    assert_eq!(questions.last().unwrap().kind, BrowserPromptKind::Submit);
    assert_eq!(
        questions.last().unwrap().label.as_deref(),
        Some("Bestellen")
    );
    assert_eq!(scene.site.count("POST", "/send"), 0, "nothing was sent");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn manuell_asks_before_a_key_and_plan_refuses_it() {
    let Some(scene) = scene_with(true, SiteLevel::Operate).await else {
        return;
    };
    open(&scene, "/keys.html").await;
    let input = json!({ "tab": "t1", "key": "ArrowRight" });

    let refused = scene
        .call("browser.press_key", input.clone(), PermissionMode::Plan)
        .await
        .expect_err("plan");
    assert_eq!(refused.code, "plan_mode");

    let before = scene.asked.lock().unwrap().len();
    let declined = scene
        .call("browser.press_key", input.clone(), PermissionMode::Manual)
        .await
        .expect_err("manual, declined");
    assert_eq!(declined.code, "user_declined");
    assert_eq!(scene.asked.lock().unwrap().len(), before + 1);

    *scene.allow.lock().unwrap() = true;
    let allowed = scene
        .call("browser.press_key", input, PermissionMode::Manual)
        .await
        .expect("manual, allowed");
    assert!(text(&allowed).contains("x=1"), "{}", text(&allowed));
}
