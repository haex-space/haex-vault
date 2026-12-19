//! Answers to web requests, permission questions, credentials per origin, limits and the allowed schemes.

use super::*;

#[test]
fn a_granted_address_answers_with_status_headers_body_and_final_address() {
    let s = setup();
    let server = s.server();
    s.mount(
        &server,
        Mock::given(method("POST"))
            .and(path("/dav/cal"))
            .respond_with(
                ResponseTemplate::new(207)
                    .insert_header("x-test", "yes")
                    .set_body_bytes(b"<multistatus/>".to_vec()),
            ),
    );
    s.grant("POST", &format!("{}/dav/*", server.uri()), "granted");
    let answer = s
        .fetch(json!({
            "url": format!("{}/dav/cal", server.uri()),
            "method": "post",
            "headers": {"Content-Type": "text/xml", "Depth": "1"},
            "body": base64::engine::general_purpose::STANDARD.encode("<propfind/>"),
        }))
        .unwrap();
    assert_eq!(answer["status"], 207);
    assert_eq!(answer["statusText"], "Multi-Status");
    assert_eq!(answer["headers"]["x-test"], "yes");
    assert_eq!(decoded(&answer), b"<multistatus/>");
    assert_eq!(answer["url"], format!("{}/dav/cal", server.uri()));
    let received = s.received(&server);
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].body, b"<propfind/>");
    assert_eq!(received[0].headers["depth"], "1");
}

#[test]
fn without_a_permission_haex_asks_for_the_origin_and_sends_nothing() {
    let s = setup();
    let server = s.server();
    let url = format!("{}/icons/a.ico", server.uri());
    let asked = s.fetch(json!({ "url": url })).unwrap_err();
    assert_eq!(asked.code.as_u16(), 1004);
    assert_eq!(
        asked.details,
        Some(json!({
            "resourceType": "web",
            "action": "GET",
            "target": format!("loopback+{}/*", server.uri()),
            "addressClass": "loopback",
        }))
    );

    s.grant("GET", &format!("{}/*", server.uri()), "granted");
    assert_eq!(
        code(s.fetch(json!({ "url": url, "method": "DELETE" }))),
        1004,
        "the method counts"
    );
    s.grant("DELETE", &format!("{}/*", server.uri()), "denied");
    assert_eq!(
        code(s.fetch(json!({ "url": url, "method": "DELETE" }))),
        1002
    );
    assert_eq!(s.received(&server).len(), 0);
}

#[test]
fn credentials_stay_with_their_origin() {
    let s = setup();
    let (first, second) = (s.server(), s.server());
    s.mount(
        &first,
        Mock::given(path("/a")).respond_with(redirect("/b", 307)),
    );
    s.mount(
        &first,
        Mock::given(path("/b")).respond_with(redirect(&format!("{}/c", second.uri()), 307)),
    );
    s.mount(
        &second,
        Mock::given(path("/c")).respond_with(ResponseTemplate::new(200)),
    );
    s.grant_server(&first);
    s.grant_server(&second);
    s.fetch(json!({
        "url": format!("{}/a", first.uri()),
        "headers": {"Authorization": "Bearer secret", "Cookie": "s=1", "X-Keep": "1"},
    }))
    .unwrap();
    let same = s.received(&first);
    assert_eq!(same.len(), 2);
    assert!(same.iter().all(|r| r.headers.contains_key("authorization")));
    let other = s.received(&second);
    assert_eq!(other.len(), 1);
    assert!(!other[0].headers.contains_key("authorization"));
    assert!(!other[0].headers.contains_key("cookie"));
    assert_eq!(other[0].headers["x-keep"], "1");
}

#[test]
fn the_answer_size_and_the_run_time_come_from_the_limits() {
    let s = setup();
    let server = s.server();
    s.mount(
        &server,
        Mock::given(path("/big"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![7; 100_000])),
    );
    s.mount(
        &server,
        Mock::given(path("/slow"))
            .respond_with(ResponseTemplate::new(200).set_delay(std::time::Duration::from_secs(5))),
    );
    s.grant_server(&server);
    let ext = s.ctx.session.extension_id.to_string();
    s.ctx
        .db
        .write_blocking(move |tx| {
            tx.execute(
                "UPDATE extension_limits SET max_response_bytes = 65536, timeout_ms = 300 \
                 WHERE extension_id = ?1",
                params![ext],
            )
            .map(drop)
        })
        .unwrap();
    assert_eq!(
        code(s.fetch(json!({ "url": format!("{}/big", server.uri()) }))),
        7000
    );
    let started = std::time::Instant::now();
    assert_eq!(
        code(s.fetch(json!({ "url": format!("{}/slow", server.uri()), "timeout": 60_000 }))),
        7000
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "the limit, not the request's own timeout"
    );
}

#[test]
fn only_http_and_https_and_no_header_of_the_connection() {
    let s = setup();
    let server = s.server();
    s.grant_server(&server);
    for url in [
        "file:///etc/passwd",
        "ftp://example.org/x",
        "data:text/plain,x",
        "not a url",
    ] {
        assert_eq!(code(s.fetch(json!({ "url": url }))), 3001, "{url}");
    }
    for header in ["Host", "Content-Length", "Transfer-Encoding", "Connection"] {
        assert_eq!(
            code(s.fetch(json!({ "url": server.uri(), "headers": { header: "x" } }))),
            3001,
            "{header}"
        );
    }
    s.mount(
        &server,
        Mock::given(path("/out")).respond_with(redirect("file:///etc/passwd", 302)),
    );
    assert_eq!(
        code(s.fetch(json!({ "url": format!("{}/out", server.uri()) }))),
        2005
    );
}

// --- Stored grants from before spec 123 (T020) ---

impl Setup {
    /// Writes a `web` row as an older version did: with `scope` chosen by the test, not by the
    /// target.
    fn put_web_row(&self, action: &str, target: &str, scope: Uuid) {
        let extension_id = self.ctx.session.extension_id;
        let (action, target) = (action.to_owned(), target.to_owned());
        self.ctx
            .db
            .write_blocking(move |tx| {
                crate::extensions::permissions::store::put(
                    tx,
                    extension_id,
                    &crate::extensions::permissions::store::NewPermission {
                        kind: "web",
                        action: &action,
                        target: &target,
                        status: "granted",
                        declared: false,
                        vault_device_uuid: scope,
                    },
                    1,
                )
                .map(drop)
                .map_err(Into::into)
            })
            .unwrap();
    }
}

#[test]
fn a_star_grant_and_a_domain_grant_stored_before_the_feature_ask_again_for_loopback() {
    let s = setup();
    let server = s.server();
    let url = format!("{}/x", server.uri());
    for target in ["*", "127.0.0.1", "localhost"] {
        s.put_web_row("*", target, crate::extensions::permissions::VAULT_WIDE);
    }
    let asked = s.fetch(json!({ "url": url })).unwrap_err();
    assert_eq!(
        asked.code.as_u16(),
        1004,
        "a star or domain grant must not cover loopback: {asked:?}"
    );
    assert_eq!(
        asked.details.unwrap()["target"],
        format!("loopback+{}/*", server.uri())
    );
    assert!(s.received(&server).is_empty(), "nothing reached the server");
}

#[test]
fn a_vault_wide_allow_of_a_loopback_address_counts_nowhere_and_a_device_one_holds() {
    let s = setup();
    let server = s.server();
    s.mount(
        &server,
        Mock::given(path("/x")).respond_with(ResponseTemplate::new(200).set_body_string("ok")),
    );
    let url = format!("{}/x", server.uri());
    s.put_web_row(
        "*",
        &format!("{}/*", server.uri()),
        crate::extensions::permissions::VAULT_WIDE,
    );
    assert_eq!(
        code(s.fetch(json!({ "url": url }))),
        1004,
        "a vault-wide allow of a loopback address is asked again on each device"
    );
    s.put_web_row("*", &format!("{}/*", server.uri()), s.ctx.device);
    assert_eq!(decoded(&s.fetch(json!({ "url": url })).unwrap()), b"ok");
}

#[test]
fn a_loopback_grant_made_by_the_question_stays_on_this_device() {
    let s = setup();
    let server = s.server();
    s.grant("*", &format!("loopback+{}/*", server.uri()), "granted");
    let extension_id = s.ctx.session.extension_id;
    let scopes: Vec<Uuid> = s
        .ctx
        .db
        .read_blocking(move |q| {
            crate::extensions::permissions::store::rows_of(q, extension_id)
                .map(|rows| rows.iter().map(|r| r.vault_device_uuid).collect())
                .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(scopes, vec![s.ctx.device], "scoped to this device");
}

#[test]
fn a_public_grant_is_unaffected_and_stays_vault_wide() {
    let s = setup();
    s.grant("GET", "https://example.org/*", "granted");
    let extension_id = s.ctx.session.extension_id;
    let scopes: Vec<Uuid> = s
        .ctx
        .db
        .read_blocking(move |q| {
            crate::extensions::permissions::store::rows_of(q, extension_id)
                .map(|rows| rows.iter().map(|r| r.vault_device_uuid).collect())
                .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(
        scopes,
        vec![crate::extensions::permissions::VAULT_WIDE],
        "a public web grant holds on every own device"
    );
}
