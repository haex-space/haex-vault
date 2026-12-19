//! How redirects are followed, re-checked against permissions and limited in number.

use super::*;

#[test]
fn a_redirect_to_an_address_without_permission_asks_for_that_address() {
    let s = setup();
    let (first, second) = (s.server(), s.server());
    s.mount(
        &first,
        Mock::given(path("/go")).respond_with(redirect(&format!("{}/there", second.uri()), 302)),
    );
    s.grant_server(&first);
    let asked = s
        .fetch(json!({ "url": format!("{}/go", first.uri()) }))
        .unwrap_err();
    assert_eq!(asked.code.as_u16(), 1004);
    assert_eq!(
        asked.details.unwrap()["target"],
        format!("loopback+{}/*", second.uri()),
        "a redirect to this computer asks for a loopback grant"
    );
    assert_eq!(s.received(&second).len(), 0, "never sent to the new target");

    s.mount(
        &second,
        Mock::given(path("/there")).respond_with(ResponseTemplate::new(200).set_body_string("ok")),
    );
    s.grant_server(&second);
    let answer = s
        .fetch(json!({ "url": format!("{}/go", first.uri()) }))
        .unwrap();
    assert_eq!(answer["url"], format!("{}/there", second.uri()));
    assert_eq!(decoded(&answer), b"ok");
}

#[test]
fn a_post_redirected_to_an_address_without_permission_answers_with_the_redirect() {
    let s = setup();
    let (first, second) = (s.server(), s.server());
    s.mount(
        &first,
        Mock::given(path("/create"))
            .respond_with(redirect(&format!("{}/created", second.uri()), 303)),
    );
    s.grant_server(&first);
    let body = base64::engine::general_purpose::STANDARD.encode("{}");
    // Asking would make the SDK send the POST again from the start: the extension gets the
    // redirect and follows it itself.
    let answer = s
        .fetch(json!({ "url": format!("{}/create", first.uri()), "method": "POST", "body": body }))
        .unwrap();
    assert_eq!(answer["status"], 303);
    assert_eq!(
        answer["headers"]["location"],
        format!("{}/created", second.uri())
    );
    assert_eq!(answer["url"], format!("{}/create", first.uri()));
    assert_eq!(s.received(&first).len(), 1, "sent once");
    assert!(s.received(&second).is_empty());
}

#[test]
fn a_patch_kept_by_a_temporary_redirect_answers_with_the_redirect() {
    let s = setup();
    let (first, second) = (s.server(), s.server());
    s.mount(
        &first,
        Mock::given(path("/item")).respond_with(redirect(&format!("{}/item", second.uri()), 307)),
    );
    s.grant_server(&first);
    let answer = s
        .fetch(json!({ "url": format!("{}/item", first.uri()), "method": "PATCH" }))
        .unwrap();
    assert_eq!(answer["status"], 307);
    assert_eq!(s.received(&first).len(), 1);
    assert!(s.received(&second).is_empty());
}

#[test]
fn a_post_redirected_to_a_denied_address_is_refused() {
    let s = setup();
    let (first, second) = (s.server(), s.server());
    s.mount(
        &first,
        Mock::given(path("/create")).respond_with(redirect(&format!("{}/x", second.uri()), 308)),
    );
    s.grant_server(&first);
    s.grant("POST", &format!("{}/*", second.uri()), "denied");
    let refused = s
        .fetch(json!({ "url": format!("{}/create", first.uri()), "method": "POST" }))
        .unwrap_err();
    assert_eq!(refused.code.as_u16(), 1002);
    assert!(s.received(&second).is_empty());
}

#[test]
fn a_see_other_redirect_turns_a_post_into_a_get_without_body() {
    let s = setup();
    let server = s.server();
    s.mount(
        &server,
        Mock::given(path("/form")).respond_with(redirect("/done", 303)),
    );
    s.mount(
        &server,
        Mock::given(method("GET"))
            .and(path("/done"))
            .respond_with(ResponseTemplate::new(200)),
    );
    s.grant("POST", &format!("{}/*", server.uri()), "granted");
    let first = s
        .fetch(json!({
            "url": format!("{}/form", server.uri()),
            "method": "POST",
            "body": base64::engine::general_purpose::STANDARD.encode("a=1"),
        }))
        .unwrap();
    assert_eq!(
        first["status"], 303,
        "the GET after the redirect needs its own permission; asking would send the POST again, \
         so the redirect is the answer"
    );
    assert_eq!(s.received(&server).len(), 1, "the POST went out once");
    s.grant("GET", &format!("{}/*", server.uri()), "granted");
    s.fetch(json!({
        "url": format!("{}/form", server.uri()),
        "method": "POST",
        "body": base64::engine::general_purpose::STANDARD.encode("a=1"),
    }))
    .unwrap();
    let last = s.received(&server).pop().unwrap();
    assert_eq!(last.method.as_str(), "GET");
    assert!(last.body.is_empty());
}

#[test]
fn ten_redirects_are_followed_and_the_eleventh_fails() {
    let s = setup();
    let server = s.server();
    for hop in 0..11 {
        s.mount(
            &server,
            Mock::given(path(format!("/r{hop}")))
                .respond_with(redirect(&format!("/r{}", hop + 1), 302)),
        );
    }
    s.mount(
        &server,
        Mock::given(path("/r11")).respond_with(ResponseTemplate::new(200)),
    );
    s.grant_server(&server);
    let ten = s
        .fetch(json!({ "url": format!("{}/r1", server.uri()) }))
        .unwrap();
    assert_eq!(ten["url"], format!("{}/r11", server.uri()));
    let eleven = s
        .fetch(json!({ "url": format!("{}/r0", server.uri()) }))
        .unwrap_err();
    assert_eq!(eleven.code.as_u16(), 2005);
}

#[test]
fn only_redirect_statuses_are_followed() {
    let s = setup();
    let server = s.server();
    s.mount(
        &server,
        Mock::given(path("/cached")).respond_with(redirect("/elsewhere", 304)),
    );
    s.grant_server(&server);
    let answer = s
        .fetch(json!({ "url": format!("{}/cached", server.uri()) }))
        .unwrap();
    assert_eq!(answer["status"], 304);
    assert_eq!(s.received(&server).len(), 1);
}

#[test]
fn a_redirect_to_this_computer_or_the_local_network_needs_its_own_grant() {
    for (to, asked_target) in [
        ("http://127.0.0.1:3791/", "loopback+http://127.0.0.1:3791/*"),
        ("http://192.168.1.1/admin", "lan+http://192.168.1.1/*"),
        ("http://[::1]:3791/", "loopback+http://[::1]:3791/*"),
    ] {
        let s = setup();
        let first = s.server();
        s.mount(
            &first,
            Mock::given(path("/go")).respond_with(redirect(to, 302)),
        );
        s.grant_server(&first);
        let asked = s
            .fetch(json!({ "url": format!("{}/go", first.uri()) }))
            .unwrap_err();
        assert_eq!(asked.code.as_u16(), 1004, "a redirect to {to}: {asked:?}");
        assert_eq!(
            asked.details.unwrap()["target"],
            asked_target,
            "a redirect to {to} asks for the class of that address"
        );
        assert_eq!(
            s.received(&first).len(),
            1,
            "only the first request was sent"
        );
    }
}
