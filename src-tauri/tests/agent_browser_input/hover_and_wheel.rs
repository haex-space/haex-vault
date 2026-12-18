//! Hover, wheel and fullscreen behaviour of pages, including read-only websites.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hovering_opens_a_menu_and_the_wheel_loads_a_list() {
    let Some(scene) = scene_with(true, SiteLevel::Operate).await else {
        return;
    };
    let page = open(&scene, "/hover.html").await;
    assert!(find(&page, "Abmelden").is_none(), "the menu is closed");
    let trigger = element(&page, "Konto")["n"].clone();
    let hovered = scene
        .auto("browser.hover", json!({ "tab": "t1", "element": trigger }))
        .await
        .expect("hovered");
    assert!(find(&hovered, "Abmelden").is_some(), "{}", hovered.result);
    assert!(
        scene.asked.lock().unwrap().is_empty(),
        "hovering asks nothing"
    );

    open(&scene, "/wheel.html").await;
    let mut moves = 0;
    let mut last = Value::Null;
    for _ in 0..30 {
        let reply = scene
            .auto(
                "browser.scroll",
                json!({ "tab": "t1", "direction": "down", "amount": "page" }),
            )
            .await
            .expect("wheel");
        last = reply.result["moved"].clone();
        if last == Value::Bool(false) {
            assert!(text(&reply).contains("Zeile 40"), "{}", text(&reply));
            break;
        }
        assert_eq!(last, Value::Bool(true));
        moves += 1;
    }
    assert_eq!(last, Value::Bool(false), "the list ends");
    assert!(moves >= 3, "the list grew while it was scrolled: {moves}");

    let pixels = scene
        .auto(
            "browser.scroll",
            json!({ "tab": "t1", "direction": "up", "amount": 100 }),
        )
        .await
        .expect("wheel up by pixels");
    assert_eq!(pixels.result["moved"], true);
    for bad in [json!(0), json!(5001), json!("far")] {
        let refused = scene
            .auto(
                "browser.scroll",
                json!({ "tab": "t1", "direction": "down", "amount": bad }),
            )
            .await
            .expect_err("amount");
        assert_eq!(refused.code, "invalid_input");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_website_that_may_only_be_read_allows_hover_and_the_wheel_but_no_key() {
    let Some(scene) = scene_with(true, SiteLevel::Read).await else {
        return;
    };
    let page = open(&scene, "/keys.html").await;
    let note = element(&page, "Notiz")["n"].clone();
    for input in [
        json!({ "tab": "t1", "key": "a", "element": note }),
        json!({ "tab": "t1", "key": "Enter" }),
    ] {
        let refused = press(&scene, input).await.expect_err("read only");
        assert_eq!(refused, "read_only_site");
    }
    let typed = scene
        .auto(
            "browser.type",
            json!({ "tab": "t1", "element": note, "text": "x", "mode": "keys" }),
        )
        .await
        .expect_err("typing");
    assert_eq!(typed.code, "read_only_site");
    // The refusal came before the field got the focus.
    let after = scene
        .auto("browser.page.read", json!({ "tab": "t1" }))
        .await
        .expect("read");
    assert!(
        !text(&after).contains("focus:note;"),
        "a read-only website was touched: {}",
        text(&after)
    );

    let hover = open(&scene, "/hover.html").await;
    let trigger = element(&hover, "Konto")["n"].clone();
    scene
        .auto("browser.hover", json!({ "tab": "t1", "element": trigger }))
        .await
        .expect("hover on a read-only website");
    open(&scene, "/wheel.html").await;
    let mut moved = false;
    for _ in 0..10 {
        let scrolled = scene
            .auto(
                "browser.scroll",
                json!({ "tab": "t1", "direction": "down" }),
            )
            .await
            .expect("wheel on a read-only website");
        if scrolled.result["moved"] == true {
            moved = true;
            break;
        }
        // `browser.open` starts navigation; on a loaded but not yet laid-out page, the first wheel
        // can land before the document becomes scrollable. Retry briefly, as the page itself does
        // when growing its list above.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(moved, "wheel on a read-only website never moved the page");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_page_that_goes_fullscreen_is_sent_back() {
    let Some(scene) = scene_with(true, SiteLevel::Operate).await else {
        return;
    };
    let page = open(&scene, "/fullscreen.html").await;
    let button = element(&page, "Vollbild")["n"].clone();
    let clicked = scene
        .auto("browser.click", json!({ "tab": "t1", "element": button }))
        .await
        .expect("clicked");
    // The marker leaves fullscreen at once and tells haex-vault; the next result says so (FR-055).
    let mut told = clicked.result["fullscreen_refused"] == true;
    let mut shown = text(&clicked);
    for _ in 0..20 {
        if told && shown.contains("an;aus;") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let read = scene
            .auto("browser.page.read", json!({ "tab": "t1" }))
            .await
            .expect("read");
        told |= read.result["fullscreen_refused"] == true;
        shown = text(&read);
    }
    assert!(shown.contains("an;aus;"), "entered and left: {shown}");
    assert!(told, "the agent was told");
}
