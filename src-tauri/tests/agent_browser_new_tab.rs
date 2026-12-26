//! Spec 065 T053 `newTab` against a real Chromium and the fixture site over HTTPS: a tab a page of
//! an agent tab opens, through `window.open` or a link with `target=_blank` (which Chromium opens
//! without an opener), loads nothing before haex-vault decided. In Auto it asks for another website: a
//! declined tab loads nothing and closes, an allowed one joins the agent's tabs with the marker. A
//! tab on an allowed website joins without a question, and at five tabs a new one closes at once.
//! Without a Chromium-based browser the test says so and stops.

#[path = "common/agent_browser_fixture.rs"]
#[allow(dead_code)]
mod agent_browser_fixture;
#[path = "common/agent_browser_scene.rs"]
mod agent_browser_scene;

use std::future::Future;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use agent_browser_scene::{content, scene_with, Scene};
use haex_lib::agent_browser::error::BrowserError;
use haex_lib::agent_browser::prompts::BrowserPromptKind;
use haex_lib::chat::tools::native_action::NativeReply;
use haex_lib::mcp_server::grants::SiteLevel;

/// The number of the element named `name` on the page of `reply`.
fn element(reply: &NativeReply, name: &str) -> Value {
    content(reply)["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|element| element["name"] == name)
        .unwrap_or_else(|| panic!("no element {name}: {}", reply.result))["n"]
        .clone()
}

fn asked(scene: &Scene) -> Vec<(BrowserPromptKind, String)> {
    scene
        .asked
        .lock()
        .unwrap()
        .iter()
        .map(|q| (q.kind, q.label.clone().unwrap_or_default()))
        .collect()
}

/// Waits up to five seconds until the user was asked `count` questions. On a busy machine a new tab
/// asks several hundred milliseconds after the page opened it.
async fn questions(scene: &Scene, count: usize) -> Vec<(BrowserPromptKind, String)> {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let questions = asked(scene);
        if questions.len() == count || Instant::now() >= until {
            assert_eq!(questions.len(), count, "{questions:?}");
            return questions;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The agent's tabs: id, website and title.
async fn tabs(scene: &Scene) -> Vec<Value> {
    let listed = action("list tabs", scene.auto("browser.tabs.list", json!({})))
        .await
        .unwrap();
    content(&listed)["tabs"].as_array().unwrap().clone()
}

/// Waits up to five seconds until the agent has `count` tabs.
async fn tab_count(scene: &Scene, count: usize) -> Vec<Value> {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let listed = tabs(scene).await;
        if listed.len() == count || Instant::now() >= until {
            assert_eq!(listed.len(), count, "{listed:?}");
            return listed;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Gives each browser action a useful failure point instead of letting a broken target wait hang
/// the whole integration-test process.
async fn action<T>(name: &str, future: impl Future<Output = T>) -> T {
    eprintln!("starting {name}");
    let result = tokio::time::timeout(Duration::from_secs(60), future)
        .await
        .unwrap_or_else(|_| panic!("timed out during {name}"));
    eprintln!("finished {name}");
    result
}

/// What the page of the browser's tab at an address containing `part` sees of the marker.
async fn marker_of(scene: &Scene, part: &str) -> Value {
    let connection = scene
        .browser
        .ensure(|| Err(BrowserError::Unavailable("already running".to_owned())))
        .await
        .unwrap();
    let targets = connection
        .call("Target.getTargets", json!({}), None)
        .await
        .unwrap();
    let target = targets["targetInfos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["type"] == "page" && t["url"].as_str().unwrap_or_default().contains(part))
        .unwrap_or_else(|| panic!("no tab at {part}: {targets}"))["targetId"]
        .clone();
    let session = connection
        .call(
            "Target.attachToTarget",
            json!({ "targetId": target, "flatten": true }),
            None,
        )
        .await
        .unwrap()["sessionId"]
        .as_str()
        .unwrap()
        .to_owned();
    connection
        .call(
            "Runtime.evaluate",
            json!({
                "expression": "({ marker: !!document.querySelector('haex-agent-marker'), \
                    title: document.title })",
                "returnByValue": true,
            }),
            Some(&session),
        )
        .await
        .unwrap()["result"]["value"]
        .clone()
}

/// Opens a page from the opener with a browser user gesture. Chromium 156 headless crashes while
/// flushing EventTiming for a real mouse click that opens a foreground popup. `window.open` still
/// creates a real popup target (including the opener relationship) and exercises the new-tab
/// guard without going through that unrelated renderer path.
async fn open_from_page(scene: &Scene, url: &str, noopener: bool) {
    let connection = scene
        .browser
        .ensure(|| Err(BrowserError::Unavailable("already running".to_owned())))
        .await
        .unwrap();
    let targets = connection
        .call("Target.getTargets", json!({}), None)
        .await
        .unwrap();
    let target = targets["targetInfos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|target| {
            target["type"] == "page"
                && target["url"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("/popup.html")
        })
        .unwrap_or_else(|| panic!("no opener page: {targets}"))["targetId"]
        .as_str()
        .unwrap()
        .to_owned();
    let session = connection
        .call(
            "Target.attachToTarget",
            json!({ "targetId": target, "flatten": true }),
            None,
        )
        .await
        .unwrap()["sessionId"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = serde_json::to_string(url).unwrap();
    let expression = if noopener {
        format!("window.open({url}, '_blank', 'noopener')")
    } else {
        format!("window.open({url})")
    };
    connection
        .call(
            "Runtime.evaluate",
            json!({ "expression": expression, "userGesture": true }),
            Some(&session),
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _ = connection
        .call("Target.getTargets", json!({}), None)
        .await
        .unwrap();
}

fn partner_requests(scene: &Scene) -> Vec<String> {
    scene
        .site
        .seen()
        .into_iter()
        .filter(|seen| seen.host.starts_with("localhost") && seen.path.starts_with("/partner"))
        .map(|seen| seen.path)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tab_a_page_opens_is_checked_before_it_loads() {
    let Some(scene) = action("start browser scene", scene_with(true, SiteLevel::Operate)).await
    else {
        return;
    };
    let page = action(
        "open starting page",
        scene.auto(
            "browser.open",
            json!({ "url": scene.site.url("/popup.html") }),
        ),
    )
    .await
    .expect("the page");

    // Declined: the other website gets no request, and the tab closes.
    let partner = scene
        .site
        .url("/partner.html?via=open")
        .replace("127.0.0.1", "localhost");
    let _ = element(&page, "Fenster öffnen");
    action("open popup", open_from_page(&scene, &partner, false)).await;
    assert_eq!(
        questions(&scene, 1).await,
        [(BrowserPromptKind::NewTab, partner)]
    );
    assert!(partner_requests(&scene).is_empty());
    tab_count(&scene, 1).await;

    // A link with `target=_blank` has no opener, yet is held just the same.
    *scene.allow.lock().unwrap() = true;
    let partner = scene
        .site
        .url("/partner.html?via=link")
        .replace("127.0.0.1", "localhost");
    let _ = element(&page, "Partner im neuen Tab");
    action("open partner link", open_from_page(&scene, &partner, true)).await;
    assert_eq!(
        questions(&scene, 2).await[1],
        (BrowserPromptKind::NewTab, partner)
    );
    let listed = tab_count(&scene, 2).await;
    let joined = listed
        .iter()
        .find(|tab| tab["title"] == "Partner")
        .unwrap_or_else(|| panic!("the new tab: {listed:?}"));
    assert_eq!(partner_requests(&scene), ["/partner.html?via=link"]);
    let read = action(
        "read partner page",
        scene.auto("browser.page.read", json!({ "tab": joined["tab"] })),
    )
    .await
    .expect("the agent reads the new tab");
    assert!(content(&read)["text"]
        .as_str()
        .unwrap()
        .contains("Partnerseite"));
    let marker = marker_of(&scene, "via=link").await;
    assert_eq!(marker["marker"], true, "{marker}");
    assert_eq!(marker["title"], "[Agent] Partner");

    // A new tab on an allowed website joins without a question.
    let _ = element(&page, "Artikel im neuen Tab");
    action(
        "open allowed article",
        open_from_page(&scene, &scene.site.url("/article.html"), true),
    )
    .await;
    tab_count(&scene, 3).await;
    assert_eq!(asked(&scene).len(), 2);

    // At five tabs, the next one a page opens closes at once.
    for _ in 0..2 {
        action(
            "open fixture tab",
            scene.auto(
                "browser.tabs.open",
                json!({ "url": scene.site.url("/index.html") }),
            ),
        )
        .await
        .expect("a tab");
    }
    action(
        "open popup at tab limit",
        open_from_page(&scene, &scene.site.url("/article.html"), true),
    )
    .await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    tab_count(&scene, 5).await;
    assert_eq!(asked(&scene).len(), 2);
}
