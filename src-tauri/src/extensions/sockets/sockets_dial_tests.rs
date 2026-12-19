//! How a connection is made (spec 123 FR-001, FR-003, FR-010): the name TLS checks and the grants
//! a redirect is checked against.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use reqwest::header::HeaderMap;
use reqwest::Url;
use uuid::Uuid;

use super::connection::{dial, tls_name, Reload};
use super::test_support::{grants_for, Behavior, Server};
use crate::extensions::web_address::SystemResolver;

#[test]
fn tls_is_asked_for_the_host_without_the_brackets_of_an_ipv6_address() {
    let name = |address: &str| tls_name(&Url::parse(address).unwrap()).to_owned();
    assert_eq!(name("wss://[::1]:9000/x"), "::1", "an IPv6 literal");
    assert_eq!(name("wss://[2001:db8::7]/"), "2001:db8::7", "a longer one");
    assert_eq!(name("wss://192.0.2.7/"), "192.0.2.7", "an IPv4 literal");
    assert_eq!(
        name("wss://Example.ORG/"),
        "example.org",
        "a name, as the URL wrote it"
    );
    // What rustls takes as a server name, brackets or not.
    let accepted = |text: &str| rustls::pki_types::ServerName::try_from(text.to_owned()).is_ok();
    assert!(
        accepted(&name("wss://[::1]/")),
        "the unbracketed IPv6 address"
    );
    assert!(
        !accepted("[::1]"),
        "the bracketed form is what the library refused"
    );
}

#[test]
fn every_hop_of_a_redirect_reads_the_grants_again() {
    let device = Uuid::new_v4();
    let target = Server::start(Behavior::Echo);
    let redirecting = Server::start(Behavior::Redirect(target.port));
    let first = redirecting.port;
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&reads);
    // The grant for the redirect target is withdrawn while the first handshake is pending: the
    // read for the second hop no longer has it.
    let reload: Box<Reload> = Box::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(grants_for(&[first], device)) })
    });
    let outcome = tauri::async_runtime::block_on(dial(
        Url::parse(&redirecting.url()).unwrap(),
        HeaderMap::new(),
        &[],
        grants_for(&[first, target.port], device),
        device,
        &SystemResolver,
        &*reload,
    ));
    let error = outcome
        .err()
        .expect("the withdrawn grant refuses the redirect target");
    assert_eq!(
        (error.code.as_u16(), reads.load(Ordering::SeqCst)),
        (1004, 1),
        "the question for the target, after one more read of the grants: {error:?}"
    );
    assert_eq!(
        target.seen.connections.load(Ordering::SeqCst),
        0,
        "nothing connected to the target"
    );
}
