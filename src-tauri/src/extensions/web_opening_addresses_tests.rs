//! Opening an address in the browser, checking its state and the behavior without a desktop.

use super::*;

#[test]
fn an_address_opens_in_the_browser_only_with_a_permission() {
    let s = setup();
    let url = "https://example.org/help";
    assert_eq!(
        code(s.call("extension_web_open", json!({ "url": url }))),
        1004
    );
    assert!(s.opened.0.lock().unwrap().is_empty());
    assert_eq!(
        code(s.call("extension_web_open", json!({ "url": "file:///etc/passwd" }))),
        3001
    );
    s.grant("GET", "https://example.org/*", "granted");
    s.call("extension_web_open", json!({ "url": url })).unwrap();
    assert_eq!(*s.opened.0.lock().unwrap(), [url]);
}

#[test]
fn checking_tells_the_state_and_grants_nothing() {
    let s = setup();
    let check = |url: &str, method: Option<&str>| {
        s.call(
            "extension_permissions_check_web",
            json!({ "url": url, "method": method }),
        )
        .unwrap()["status"]
            .clone()
    };
    assert_eq!(check("https://example.org/x", None), "ask");
    s.grant("GET", "https://example.org/*", "granted");
    assert_eq!(check("https://example.org/x", None), "granted");
    assert_eq!(check("https://example.org/x", Some("PUT")), "ask");
    assert_eq!(check("file:///etc/passwd", None), "denied");
    // `fetch` refuses `*` as a method, so no grant covers it.
    s.grant("*", "https://example.org/*", "granted");
    assert_eq!(check("https://example.org/x", Some("*")), "denied");
}

#[test]
fn without_a_desktop_opening_is_not_available() {
    let s = setup();
    let host = Arc::new(ExtensionHost::default());
    let ctx = CallContext {
        db: s.ctx.db.clone(),
        session: host
            .frames
            .open(s.ctx.session.extension_id, Uuid::nil(), "tab"),
        host,
        device: s.ctx.device,
        backend_deadline: None,
        emitter: Arc::new(Silent),
    };
    s.grant("GET", "https://example.org/*", "granted");
    assert_eq!(
        code(open(&ctx, &json!({ "url": "https://example.org/" }))),
        8001
    );
}
