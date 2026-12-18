//! Which address a `web` request may reach (spec 123 US3, scenarios 1 to 9): an injected resolver
//! stands in for the DNS, so every answer is chosen by the test. Messages name the address and
//! the decision.

use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde_json::Value;
use uuid::Uuid;

use super::{cache, AddressResolver, Gate, Vetted};
use crate::extensions::error::BridgeError;
use crate::extensions::permissions::{Action, Permission, WebRequest, VAULT_WIDE};
use crate::host_listeners::bind_tcp;

/// Answers from a table and counts the lookups; a host with several answers gives them one per
/// lookup, the last one again afterwards.
#[derive(Default)]
struct Table {
    answers: Mutex<HashMap<String, Vec<Vec<IpAddr>>>>,
    lookups: AtomicUsize,
}

impl Table {
    fn with(host: &str, answers: &[&[&str]]) -> Self {
        let table = Self::default();
        table.answers.lock().unwrap().insert(
            host.to_owned(),
            answers
                .iter()
                .map(|answer| answer.iter().map(|ip| ip.parse().unwrap()).collect())
                .collect(),
        );
        table
    }

    fn lookups(&self) -> usize {
        self.lookups.load(Ordering::SeqCst)
    }
}

impl AddressResolver for Table {
    async fn lookup(&self, host: &str, _port: u16) -> io::Result<Vec<IpAddr>> {
        self.lookups.fetch_add(1, Ordering::SeqCst);
        let mut answers = self.answers.lock().unwrap();
        let list = answers
            .get_mut(host)
            .ok_or_else(|| io::Error::other("no such host"))?;
        Ok(if list.len() > 1 {
            list.remove(0)
        } else {
            list[0].clone()
        })
    }
}

/// How many clients are cached for `host`.
fn cached_clients_of(host: &str) -> usize {
    cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .keys()
        .filter(|(cached, _)| cached == host)
        .count()
}

fn device() -> Uuid {
    Uuid::from_u128(0x1111)
}

fn grant(action: &str, target: &str) -> Permission {
    let loopback_or_lan = target.contains("loopback+")
        || target.contains("lan+")
        || target.contains("127.0.0.1")
        || target.contains("192.168.");
    let scope = if loopback_or_lan {
        device()
    } else {
        VAULT_WIDE
    };
    Permission::from_row("web", action, target, "granted", scope)
        .unwrap_or_else(|| panic!("{target} should parse"))
}

fn denied(action: &str, target: &str) -> Permission {
    Permission::from_row("web", action, target, "denied", device())
        .unwrap_or_else(|| panic!("{target} should parse"))
}

fn get() -> Action {
    Action::Method("GET".into())
}

async fn vet(
    table: &Table,
    grants: &[Permission],
    action: &Action,
    url: &str,
) -> Result<Vetted, BridgeError> {
    let gate = Gate {
        grants,
        device: device(),
        resolver: table,
    };
    gate.vet(action, &WebRequest::parse_socket(url).expect(url))
        .await
}

fn details(error: &BridgeError) -> Value {
    error.details.clone().unwrap_or(Value::Null)
}

/// The question the host raised: `(target, addressClass)`, or a panic that names `what`.
fn asked(result: Result<Vetted, BridgeError>, what: &str) -> (String, Option<String>) {
    let error = result.expect_err(what);
    assert_eq!(error.code.as_u16(), 1004, "{what}: {error:?}");
    let details = details(&error);
    (
        details["target"].as_str().unwrap().to_owned(),
        details["addressClass"].as_str().map(str::to_owned),
    )
}

#[tokio::test]
async fn a_name_that_resolves_to_loopback_is_not_covered_by_a_domain_grant() {
    let table = Table::with("app.example.org", &[&["127.0.0.1"]]);
    let grants = [grant("*", "*.example.org")];
    let (target, class) = asked(
        vet(&table, &grants, &get(), "https://app.example.org/x").await,
        "a loopback answer under a domain grant",
    );
    assert_eq!(target, "loopback+https://app.example.org/*");
    assert_eq!(class.as_deref(), Some("loopback"));
    assert_eq!(table.lookups(), 1);
}

#[tokio::test]
async fn a_name_that_resolves_into_the_local_network_is_not_covered_either() {
    let table = Table::with("nas.example.org", &[&["192.168.1.20"]]);
    let grants = [grant("*", "*.example.org")];
    let (target, class) = asked(
        vet(&table, &grants, &get(), "https://nas.example.org/").await,
        "a local network answer under a domain grant",
    );
    assert_eq!(target, "lan+https://nas.example.org/*");
    assert_eq!(class.as_deref(), Some("localNetwork"));
}

#[tokio::test]
async fn a_star_grant_stored_before_this_feature_asks_again_for_loopback() {
    let table = Table::with("app.example.org", &[&["::1"]]);
    let grants = [grant("*", "*")];
    let (target, _) = asked(
        vet(&table, &grants, &get(), "http://app.example.org:8080/").await,
        "a star grant for a loopback answer",
    );
    assert_eq!(target, "loopback+http://app.example.org:8080/*");
}

#[tokio::test]
async fn the_address_that_was_checked_is_the_one_used_not_the_next_answer() {
    let table = Table::with("rebind.example.org", &[&["203.0.113.9"], &["127.0.0.1"]]);
    let grants = [grant("*", "*.example.org")];
    let first = vet(&table, &grants, &get(), "https://rebind.example.org/")
        .await
        .expect("a public first answer");
    assert_eq!(
        first.addresses,
        vec!["203.0.113.9".parse::<IpAddr>().unwrap()],
        "the vetted addresses are the first answer"
    );
    // The client built from it resolves to the vetted address only.
    let gate = Gate {
        grants: &grants,
        device: device(),
        resolver: &table,
    };
    let _client = gate.client("rebind.example.org", &first);
    // The second answer is loopback: a second check refuses it.
    asked(
        vet(&table, &grants, &get(), "https://rebind.example.org/").await,
        "the second, loopback answer",
    );
}

#[tokio::test]
async fn only_the_public_address_of_a_mixed_answer_is_connected_to() {
    let table = Table::with(
        "mixed.example.org",
        &[&["127.0.0.1", "203.0.113.9", "192.168.1.1"]],
    );
    let grants = [grant("*", "mixed.example.org")];
    let vetted = vet(&table, &grants, &get(), "https://mixed.example.org/")
        .await
        .expect("a public address is among them");
    assert_eq!(
        vetted.addresses,
        vec!["203.0.113.9".parse::<IpAddr>().unwrap()],
        "only the public address is kept"
    );
}

#[tokio::test]
async fn every_spelling_of_loopback_asks_for_loopback_without_a_lookup() {
    for url in [
        "http://127.1/",
        "http://2130706433/",
        "http://0x7f.0.0.1/",
        "http://[::ffff:127.0.0.1]/",
        "http://[::1]/",
        "http://localhost./",
        "http://LOCALHOST/",
        "http://app.localhost/",
    ] {
        let table = Table::default();
        let (target, class) = asked(
            vet(&table, &[grant("*", "*")], &get(), url).await,
            &format!("{url} under a star grant"),
        );
        assert!(
            target.starts_with("loopback+http://"),
            "{url} should ask for a loopback grant, asked {target}"
        );
        assert_eq!(class.as_deref(), Some("loopback"), "{url}");
        assert_eq!(table.lookups(), 0, "{url} needs no lookup");
    }
}

#[tokio::test]
async fn the_spellings_of_the_local_network_ask_for_a_lan_grant() {
    for url in [
        "http://192.168.1.20:8080/",
        "http://3232235796:8080/",
        "http://[fd00::1]/",
        "http://[::ffff:10.0.0.1]/",
        "http://100.100.1.1/",
    ] {
        let table = Table::default();
        let (target, class) = asked(
            vet(&table, &[grant("*", "*")], &get(), url).await,
            &format!("{url} under a star grant"),
        );
        assert!(
            target.starts_with("lan+http://"),
            "{url} should ask for a lan grant, asked {target}"
        );
        assert_eq!(class.as_deref(), Some("localNetwork"), "{url}");
    }
}

#[tokio::test]
async fn a_loopback_grant_with_all_ports_never_reaches_a_port_the_host_listens_on() {
    let bridge = bind_tcp(("127.0.0.1", 0)).await.unwrap();
    let media = bind_tcp(("127.0.0.1", 0)).await.unwrap();
    let grants = [
        grant("*", "loopback+http://127.0.0.1:*/*"),
        grant("*", "loopback+http://localhost:*/*"),
        grant("*", "loopback+http://[::1]:*/*"),
        grant("connect", "loopback+http://127.0.0.1:*/*"),
    ];
    let mut answers = Vec::new();
    for port in [
        bridge.local_addr().unwrap().port(),
        media.local_addr().unwrap().port(),
    ] {
        for (host, action) in [
            ("127.0.0.1", get()),
            ("localhost", get()),
            ("[::1]", get()),
            ("127.0.0.1", Action::Connect),
        ] {
            let url = format!("http://{host}:{port}/");
            let error = vet(&Table::default(), &grants, &action, &url)
                .await
                .expect_err(&url);
            assert_eq!(error.code.as_u16(), 1002, "{url}: {error:?}");
            assert_eq!(details(&error)["reason"], "refused_address", "{url}");
            answers.push((error.message.clone(), details(&error)["reason"].clone()));
        }
    }
    assert!(
        answers.windows(2).all(|pair| pair[0] == pair[1]),
        "the answer must not tell which service listens there: {answers:?}"
    );
    // A port nobody listens on is allowed by the same grants.
    let free = {
        let listener = bind_tcp(("127.0.0.1", 0)).await.unwrap();
        listener.local_addr().unwrap().port()
    };
    let vetted = vet(
        &Table::default(),
        &grants,
        &get(),
        &format!("http://127.0.0.1:{free}/"),
    )
    .await
    .expect("a free port is covered by the all-ports grant");
    assert!(vetted.literal);
}

#[tokio::test]
async fn an_own_port_is_refused_before_any_question() {
    let own = bind_tcp(("127.0.0.1", 0)).await.unwrap();
    let port = own.local_addr().unwrap().port();
    // No grant at all: still no question.
    let error = vet(
        &Table::default(),
        &[],
        &get(),
        &format!("http://127.0.0.1:{port}/"),
    )
    .await
    .expect_err("an own port");
    assert_eq!(error.code.as_u16(), 1002, "{error:?}");
}

#[tokio::test]
async fn a_local_network_grant_covers_exactly_its_address_and_port() {
    let table = Table::default();
    let grants = [grant("*", "lan+http://192.168.1.20:8080/*")];
    let vetted = vet(&table, &grants, &get(), "http://192.168.1.20:8080/status")
        .await
        .expect("exactly the granted address");
    assert!(vetted.literal);
    for url in [
        "http://192.168.1.20:8081/",
        "http://192.168.1.21:8080/",
        "https://192.168.1.20:8080/",
    ] {
        let (target, class) = asked(
            vet(&table, &grants, &get(), url).await,
            &format!("{url} is not the granted address"),
        );
        assert!(target.starts_with("lan+"), "{url}: {target}");
        assert_eq!(class.as_deref(), Some("localNetwork"));
    }
}

#[tokio::test]
async fn a_redirect_target_needs_a_grant_of_its_own_class() {
    // The target of a redirect is vetted like a first request.
    let table = Table::default();
    let grants = [grant("*", "https://public.example.org/*")];
    for (url, prefix) in [
        ("http://127.0.0.1:3791/", "loopback+http://127.0.0.1:3791/*"),
        ("http://192.168.1.1/", "lan+http://192.168.1.1/*"),
    ] {
        let (target, _) = asked(
            vet(&table, &grants, &get(), url).await,
            &format!("a redirect to {url} under a public grant"),
        );
        assert_eq!(target, prefix);
    }
}

#[tokio::test]
async fn a_denied_class_is_refused_not_asked() {
    let table = Table::with("app.example.org", &[&["127.0.0.1"]]);
    let grants = [
        grant("*", "*.example.org"),
        denied("*", "loopback+https://app.example.org/*"),
    ];
    let error = vet(&table, &grants, &get(), "https://app.example.org/")
        .await
        .expect_err("a denied loopback class");
    assert_eq!(error.code.as_u16(), 1002, "{error:?}");
}

#[tokio::test]
async fn nothing_is_resolved_before_a_grant_names_the_host() {
    let table = Table::with("secret.example.org", &[&["203.0.113.9"]]);
    let (target, class) = asked(
        vet(&table, &[], &get(), "https://secret.example.org/").await,
        "a name without any grant",
    );
    assert_eq!(target, "https://secret.example.org/*");
    assert_eq!(class, None);
    assert_eq!(table.lookups(), 0, "no lookup without a grant");
    // A grant for another host says nothing about this one.
    let (_, _) = asked(
        vet(
            &table,
            &[grant("*", "other.example.org")],
            &get(),
            "https://secret.example.org/",
        )
        .await,
        "a grant for another host",
    );
    assert_eq!(table.lookups(), 0);
}

#[tokio::test]
async fn a_name_that_does_not_resolve_is_a_web_error() {
    let table = Table::default();
    let error = vet(
        &table,
        &[grant("*", "gone.example.org")],
        &get(),
        "https://gone.example.org/",
    )
    .await
    .expect_err("an unknown name");
    assert_eq!(error.code.as_u16(), 2005, "{error:?}");
}

#[tokio::test]
async fn a_name_with_a_grant_connects_through_one_client_per_address_set() {
    let host = "cache-test.example.org";
    let table = Table::with(host, &[&["203.0.113.9"]]);
    let grants = [grant("*", host)];
    let gate = Gate {
        grants: &grants,
        device: device(),
        resolver: &table,
    };
    let url = format!("https://{host}/");
    let first = vet(&table, &grants, &get(), &url).await.unwrap();
    gate.client(host, &first);
    gate.client(host, &first);
    assert_eq!(
        cached_clients_of(host),
        1,
        "two requests to one host and address set share one client"
    );
    let changed = Vetted {
        addresses: vec!["203.0.113.10".parse().unwrap()],
        literal: false,
    };
    gate.client(host, &changed);
    assert_eq!(
        cached_clients_of(host),
        2,
        "a changed answer builds another client"
    );
}

/// Answers every request with `200 ok` on a loopback port; the listener is bound without
/// `host_listeners`, so the port is not one of the host's own.
async fn local_server() -> u16 {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buffer = [0u8; 1024];
                let _ = stream.read(&mut buffer).await;
                let _ = stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
                    )
                    .await;
            });
        }
    });
    port
}

#[tokio::test]
async fn a_client_connects_to_the_vetted_address_under_every_spelling_of_the_name() {
    // These names exist in no DNS: a request reaches the server only through the pin. A name
    // with a trailing dot is a second spelling, and a pin on the first would not hold for it.
    let port = local_server().await;
    let vetted = Vetted {
        addresses: vec!["127.0.0.1".parse().unwrap()],
        literal: false,
    };
    let gate = Gate {
        grants: &[],
        device: device(),
        resolver: &Table::default(),
    };
    for host in ["pinned.example.test", "pinned.example.test.", "localhost."] {
        let url = format!("http://{host}:{port}/");
        let client = gate.client(host, &vetted);
        let response = client
            .get(&url)
            .send()
            .await
            .unwrap_or_else(|error| panic!("{url} should reach the pinned address: {error}"));
        assert_eq!(response.status().as_u16(), 200, "{url}");
        assert_eq!(response.text().await.unwrap(), "ok", "{url}");
    }
}

#[path = "web_address_guard_tests.rs"]
mod guard;

#[path = "web_address_denial_tests.rs"]
mod denial;
