//! Spec 065 FR-045 against a real Chromium and the fixture site over HTTPS: requests a filter list
//! blocks never leave the browser and raise no question, a request no list names goes on, a page a
//! list blocks fails with its own code, and with no filter nothing is blocked. The page sends no
//! `Referer`, so a rule bound to its website applies only when the page is known as the source. Without a
//! Chromium-based browser the test says so and stops.

#[path = "common/agent_browser_fixture.rs"]
#[allow(dead_code)]
mod agent_browser_fixture;
#[path = "common/agent_browser_scene.rs"]
mod agent_browser_scene;

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;

use agent_browser_scene::{agent, content, scene_with, Scene};
use haex_lib::agent_browser::cdp::Connection;
use haex_lib::agent_browser::error::BrowserError;
use haex_lib::agent_browser::filters::{LiveFilter, TrackerFilter};
use haex_lib::mcp_server::grants::SiteLevel;

const LIST: &str =
    "/ads/\n/blocked.html$document\n/ad-popup.html$document\n||localhost^$image,domain=127.0.0.1\n";

const PARTNER_IMAGE: &str = "/images/logo.gif?partner";

async fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "waited for: {what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn filter_on(scene: &Scene) {
    let live = LiveFilter::default();
    live.set(Some(Arc::new(TrackerFilter::new([LIST.to_owned()]))));
    *scene.env.filter.lock().unwrap() = Some(live);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_filter_lists_block_trackers_before_anything_asks() {
    let Some(scene) = scene_with(true, SiteLevel::Operate).await else {
        return;
    };
    filter_on(&scene);

    // The page loads; what the list names never leaves the browser, the rest goes on.
    let page = scene
        .auto(
            "browser.open",
            json!({ "url": scene.site.url("/tracked.html") }),
        )
        .await
        .expect("the page opens");
    assert_eq!(content(&page)["title"], "Mit Trackern");
    wait_until("the page's own files", || {
        scene.site.count("GET", "/lib.js") == 1 && scene.site.count("GET", "/images/logo.gif") == 1
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        scene.site.count("GET", "/ads/pixel.gif"),
        0,
        "pixel blocked"
    );
    assert_eq!(
        scene.site.count("GET", "/ads/track.js"),
        0,
        "script blocked"
    );
    assert_eq!(
        scene.site.count("GET", PARTNER_IMAGE),
        0,
        "the rule bound to the page's website applies without a Referer"
    );
    assert!(
        scene.asked.lock().unwrap().is_empty(),
        "a blocked tracker raises no question: {:?}",
        scene.asked.lock().unwrap()
    );

    // A page a list blocks fails with its own code and is never requested.
    let refused = scene
        .auto(
            "browser.open",
            json!({ "url": scene.site.url("/blocked.html") }),
        )
        .await
        .expect_err("blocked");
    assert_eq!(refused.code, "blocked_by_filter");
    assert_eq!(scene.site.count("GET", "/blocked.html"), 0);

    scene.browser.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_a_filter_nothing_is_blocked() {
    let Some(scene) = scene_with(true, SiteLevel::Operate).await else {
        return;
    };
    scene
        .auto(
            "browser.open",
            json!({ "url": scene.site.url("/tracked.html") }),
        )
        .await
        .expect("the page opens");
    wait_until("the tracker's files", || {
        scene.site.count("GET", "/ads/pixel.gif") == 1
            && scene.site.count("GET", "/ads/track.js") == 1
            && scene.site.count("GET", PARTNER_IMAGE) == 1
    })
    .await;
    scene.browser.stop().await.unwrap();
}

/// A page that opens an advertisement in a new tab on a click: when the lists block the tab's page,
/// the tab closes itself and the agent is told, instead of finding a tab stuck on an error page.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tab_a_page_opens_for_an_advertisement_closes_itself() {
    let Some(scene) = scene_with(true, SiteLevel::Operate).await else {
        return;
    };
    filter_on(&scene);
    let page = scene
        .auto(
            "browser.open",
            json!({ "url": scene.site.url("/popunder.html") }),
        )
        .await
        .expect("the page opens");
    let play = content(&page)["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|element| element["name"] == "Abspielen")
        .unwrap()["n"]
        .clone();
    let clicked = scene
        .auto("browser.click", json!({ "tab": "t1", "element": play }))
        .await
        .expect("clicked");
    assert!(content(&clicked)["text"]
        .as_str()
        .unwrap()
        .contains("läuft"));

    // The advertisement's tab closes; the agent hears of it once, in the click or the next result.
    let mut told = clicked.result["popups_closed"].as_u64().unwrap_or(0);
    let until = Instant::now() + Duration::from_secs(10);
    while told == 0 || scene.site.count("GET", "/ad-popup.html") != 0 {
        assert!(Instant::now() < until, "waited for the tab to close");
        tokio::time::sleep(Duration::from_millis(200)).await;
        let read = scene
            .auto("browser.page.read", json!({ "tab": "t1" }))
            .await
            .expect("read");
        told += read.result["popups_closed"].as_u64().unwrap_or(0);
        if told > 0 {
            break;
        }
    }
    assert_eq!(told, 1);
    assert_eq!(scene.site.count("GET", "/ad-popup.html"), 0, "never loaded");
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let listed = scene.auto("browser.tabs.list", json!({})).await.unwrap();
        let tabs = content(&listed)["tabs"].as_array().unwrap().len();
        if tabs == 1 {
            break;
        }
        assert!(
            Instant::now() < until,
            "the advertisement's tab is still open: {tabs}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    scene.browser.stop().await.unwrap();
}

async fn connection(scene: &Scene) -> Arc<Connection> {
    scene
        .browser
        .ensure(|| Err(BrowserError::Unavailable("already running".to_owned())))
        .await
        .expect("the browser runs")
}

/// Waits until the page of `target` has loaded, asking it through a session of the test's own.
async fn wait_for_title(connection: &Connection, target: &str, title: &str) {
    let attached = connection
        .call(
            "Target.attachToTarget",
            json!({ "targetId": target, "flatten": true }),
            None,
        )
        .await
        .expect("attached");
    let session = attached["sessionId"].as_str().unwrap().to_owned();
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let read = connection
            .call(
                "Runtime.evaluate",
                json!({ "expression": "document.readyState === 'complete' ? document.title : ''" }),
                Some(&session),
            )
            .await
            .expect("evaluated");
        if read["result"]["value"] == title {
            return;
        }
        assert!(Instant::now() < until, "waited for the page {title}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// A tab the user opens (no session holds it) is filtered like an agent's tab, so manual browsing
/// in the agent browser stays free of what the lists name (FR-045, amended 2026-12-03).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tab_the_user_opens_is_filtered() {
    let Some(scene) = scene_with(true, SiteLevel::Operate).await else {
        return;
    };
    filter_on(&scene);
    scene.auto("browser.tabs.list", json!({})).await.unwrap();
    let connection = connection(&scene).await;

    let created = connection
        .call(
            "Target.createTarget",
            json!({ "url": scene.site.url("/tracked.html") }),
            None,
        )
        .await
        .expect("a tab");
    wait_for_title(
        &connection,
        created["targetId"].as_str().unwrap(),
        "Mit Trackern",
    )
    .await;
    wait_until("the page's own files", || {
        scene.site.count("GET", "/lib.js") == 1
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        scene.site.count("GET", "/ads/pixel.gif"),
        0,
        "pixel blocked"
    );
    assert_eq!(
        scene.site.count("GET", "/ads/track.js"),
        0,
        "script blocked"
    );
    scene.browser.stop().await.unwrap();
}

/// The tab an agent worked in stays open when its session ends, and its page keeps being filtered
/// when the user goes on in it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tab_stays_filtered_after_its_session_ended() {
    let Some(scene) = scene_with(true, SiteLevel::Operate).await else {
        return;
    };
    filter_on(&scene);
    scene
        .auto(
            "browser.open",
            json!({ "url": scene.site.url("/index.html") }),
        )
        .await
        .expect("the page opens");
    scene.sessions.end(&agent()).await;
    let connection = connection(&scene).await;
    let targets = connection
        .call("Target.getTargets", json!({}), None)
        .await
        .expect("targets");
    let target = targets["targetInfos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|info| {
            info["type"] == "page" && info["url"].as_str().unwrap().ends_with("/index.html")
        })
        .expect("the tab is still open")["targetId"]
        .as_str()
        .unwrap()
        .to_owned();

    // The user goes on in it.
    let attached = connection
        .call(
            "Target.attachToTarget",
            json!({ "targetId": target, "flatten": true }),
            None,
        )
        .await
        .expect("attached");
    let session = attached["sessionId"].as_str().unwrap().to_owned();
    connection
        .call(
            "Page.navigate",
            json!({ "url": scene.site.url("/tracked.html") }),
            Some(&session),
        )
        .await
        .expect("navigated");
    wait_for_title(&connection, &target, "Mit Trackern").await;
    wait_until("the page's own files", || {
        scene.site.count("GET", "/lib.js") == 1
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        scene.site.count("GET", "/ads/pixel.gif"),
        0,
        "pixel blocked"
    );
    assert_eq!(
        scene.site.count("GET", "/ads/track.js"),
        0,
        "script blocked"
    );
    scene.browser.stop().await.unwrap();
}
