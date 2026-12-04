use std::collections::BTreeSet;

use super::*;

#[test]
fn inline_scripts_are_hashed_and_scripts_with_src_are_not() {
    let html = concat!(
        "<head><script>window.__NUXT__={}</script>",
        "<script type=\"module\" src=\"./_nuxt/a.js\"></script>",
        "<SCRIPT data-src='x'>one()</SCRIPT>",
        "<script\nsrc=./b.js></script>",
        "<scripts>not a script</scripts>",
        "<script type=\"importmap\">{\"imports\":{}}</script></head>"
    );
    assert_eq!(
        inline_script_hashes(html),
        vec![
            source_hash("window.__NUXT__={}"),
            source_hash("one()"),
            source_hash("{\"imports\":{}}"),
        ]
    );
}

#[test]
fn a_known_script_has_the_hash_a_browser_computes() {
    // `echo -n "alert(1)" | openssl dgst -sha256 -binary | base64`
    assert_eq!(
        source_hash("alert(1)"),
        "'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='"
    );
}

#[test]
fn the_policy_allows_only_the_prefix_and_the_hashes() {
    let prefix = "haex-ext://localhost/0123/";
    let policy = policy(prefix, &BTreeSet::from(["'sha256-AAA='".to_string()]), None);
    assert!(policy.starts_with(
        "default-src 'none'; script-src haex-ext://localhost/0123/ 'wasm-unsafe-eval' 'sha256-AAA=';"
    ));
    for forbidden in ["'unsafe-eval'", "ipc:", "ipc.localhost", "https:", " * "] {
        assert!(!policy.contains(forbidden), "{forbidden} in {policy}");
    }
    let script_src = policy
        .split(';')
        .find(|d| d.trim_start().starts_with("script-src"))
        .unwrap();
    assert!(!script_src.contains("unsafe-inline"), "{script_src}");
    assert!(policy.contains("frame-src 'none'"));
    assert!(policy.contains("form-action 'none'"));
    assert!(policy.contains("frame-ancestors "));
}

const PREFIX: &str = "haex-ext://localhost/0123/";
const STREAMS: &str = "http://127.0.0.1:41873/0123/";

fn directive(policy: &str, name: &str) -> String {
    policy
        .split(';')
        .map(str::trim)
        .find(|d| d.starts_with(name))
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn a_stream_prefix_joins_media_src_and_connect_src_after_the_bundle_prefix() {
    let policy = policy(PREFIX, &BTreeSet::new(), Some(STREAMS));
    assert_eq!(
        directive(&policy, "media-src"),
        format!("media-src {PREFIX} data: blob: {STREAMS}")
    );
    assert_eq!(
        directive(&policy, "connect-src"),
        format!("connect-src {PREFIX} {STREAMS}")
    );
}

#[test]
fn without_a_stream_prefix_the_policy_is_what_it_was() {
    let policy = policy(PREFIX, &BTreeSet::from(["'sha256-AAA='".to_string()]), None);
    assert_eq!(
        policy,
        format!(
            "default-src 'none'; script-src {PREFIX} 'wasm-unsafe-eval' 'sha256-AAA='; \
             style-src {PREFIX} 'unsafe-inline'; img-src {PREFIX} data: blob:; \
             font-src {PREFIX} data:; media-src {PREFIX} data: blob:; connect-src {PREFIX}; \
             worker-src {PREFIX} blob:; frame-src 'none'; object-src 'none'; base-uri 'none'; \
             form-action 'none'; frame-ancestors {}",
            haex_origins()
        )
    );
}

#[test]
fn a_stream_prefix_changes_no_other_directive() {
    let hashes = BTreeSet::from(["'sha256-AAA='".to_string()]);
    let with = policy(PREFIX, &hashes, Some(STREAMS));
    let without = policy(PREFIX, &hashes, None);
    assert_eq!(with.replace(&format!(" {STREAMS}"), ""), without);
    assert_eq!(with.matches(STREAMS).count(), 2);
}

#[test]
fn the_stream_prefix_is_never_a_wildcard_nor_the_whole_origin() {
    let policy = policy(PREFIX, &BTreeSet::new(), Some(STREAMS));
    assert!(!policy.contains(":*"), "{policy}");
    // The path part stays: the origin alone would let a frame reach every extension's streams.
    assert!(!policy.contains("127.0.0.1:41873;"), "{policy}");
    assert!(!policy.contains("127.0.0.1:41873 "), "{policy}");
}
