//! Spec 065 T113 (stage A) against a real Chromium and the fixture site over HTTPS: keys, hover and
//! the mouse wheel, the wider element list and players (US7). A key goes under the rules of a click
//! (FR-062): Enter on a button that submits asks, a refused key never reaches the page, a website
//! that may only be read allows hovering and the wheel but no key. Elements in open shadow roots and
//! widgets found by their look are listed and work; a canvas takes keys; a player is steered by
//! `browser.media` as a change; the elements of a frame of another website are listed after those
//! of the page and work, even when the frame lies far down. Without a Chromium-based browser the test says so and stops.

#[path = "common/agent_browser_fixture.rs"]
#[allow(dead_code)]
mod agent_browser_fixture;
#[path = "common/agent_browser_scene.rs"]
mod agent_browser_scene;

use serde_json::{json, Value};

use agent_browser_scene::{content, scene_with, Scene};
use haex_lib::agent_browser::prompts::BrowserPromptKind;
use haex_lib::agent_browser::sites::Site;
use haex_lib::chat::tools::native_action::NativeReply;
use haex_lib::chat::tools::permission::PermissionMode;
use haex_lib::mcp_server::grants::{SiteGrant, SiteLevel};

#[path = "agent_browser_input/frames.rs"]
mod frames;
#[path = "agent_browser_input/hover_and_wheel.rs"]
mod hover_and_wheel;
#[path = "agent_browser_input/keys.rs"]
mod keys;
#[path = "agent_browser_input/widgets.rs"]
mod widgets;

fn find(reply: &NativeReply, name: &str) -> Option<Value> {
    content(reply)["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|element| element["name"] == name)
        .cloned()
}

fn element(reply: &NativeReply, name: &str) -> Value {
    find(reply, name).unwrap_or_else(|| panic!("no element {name}: {}", reply.result))
}

fn text(reply: &NativeReply) -> String {
    content(reply)["text"].as_str().unwrap().to_owned()
}

async fn open(scene: &Scene, path: &str) -> NativeReply {
    scene
        .auto("browser.open", json!({ "url": scene.site.url(path) }))
        .await
        .unwrap_or_else(|error| panic!("open {path}: {error:?}"))
}

async fn press(scene: &Scene, input: Value) -> Result<NativeReply, String> {
    scene
        .auto("browser.press_key", input)
        .await
        .map_err(|error| error.code.to_string())
}
