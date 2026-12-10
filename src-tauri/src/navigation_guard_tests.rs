use url::Url;

use super::allowed;

fn url(text: &str) -> Url {
    Url::parse(text).expect("a test url")
}

#[test]
fn the_app_and_its_extension_frames_may_navigate() {
    for address in [
        "tauri://localhost/",
        "tauri://localhost/chat/abc?x=1#top",
        "http://tauri.localhost/",
        "https://tauri.localhost/settings",
        "haex-ext://localhost/0123/index.html",
        "http://haex-ext.localhost/0123/index.html",
        "about:blank",
        "about:srcdoc",
    ] {
        assert!(allowed(&url(address), false), "{address} is refused");
    }
}

#[test]
fn a_page_of_another_origin_may_not_take_the_window() {
    for address in [
        "https://example.org/",
        "http://example.org/",
        "https://tauri.localhost.example.org/",
        "http://tauri.localhost.example.org/",
        "https://example.org/tauri://localhost/",
        "http://localhost.example.org:3030/",
        "tauri://evil/",
        "haex-ext://evil/",
        "file:///etc/passwd",
        "data:text/html,<p>hi</p>",
        "javascript:alert(1)",
        "ftp://tauri.localhost/",
        "http://127.0.0.1:9999/",
        "http://user@example.org/",
    ] {
        assert!(!allowed(&url(address), false), "{address} is allowed");
    }
}

#[test]
fn the_dev_server_is_the_app_only_in_a_debug_build() {
    assert_eq!(
        allowed(&url("http://localhost:3030/chat"), false),
        cfg!(debug_assertions)
    );
    for address in [
        "http://localhost:3031/",
        "http://localhost:5173/",
        "http://127.0.0.1:5173/",
        "http://localhost/",
    ] {
        assert!(!allowed(&url(address), false), "{address} is allowed");
    }
}

#[test]
fn the_probe_may_frame_the_loopback_while_it_runs() {
    assert!(allowed(&url("http://127.0.0.1:41234/probe"), true));
    assert!(!allowed(&url("http://127.0.0.1:41234/probe"), false));
    assert!(!allowed(&url("https://example.org/"), true));
}
