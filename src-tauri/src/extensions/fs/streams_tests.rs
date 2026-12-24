//! Tests for the streams of files (spec 109 US1): the same decisions as `read_file`, a range read
//! through the address, the limit per frame, and the four ways a stream ends.

// The tests make files and set permissions directly.
#![allow(clippy::disallowed_methods)]

use std::io::{Read, Write};
use std::net::TcpStream;

use serde_json::Value;
use tokio::runtime::Runtime;
use tokio_util::sync::CancellationToken;

use super::super::test_support::{setup, Setup};
use super::*;
use crate::extensions::bridge::dispatch::call;
use crate::extensions::bridge::frames::FrameSource;
use crate::files::media::MediaServer;

/// A setup with a running media server, which lives as long as the runtime.
struct Rig {
    s: Setup,
    media: MediaServer,
    _runtime: Runtime,
}

fn rig() -> Rig {
    let s = setup();
    let runtime = Runtime::new().unwrap();
    let media = runtime
        .block_on(MediaServer::start(CancellationToken::new()))
        .unwrap();
    s.host.fs.set_media(media.clone());
    Rig {
        s,
        media,
        _runtime: runtime,
    }
}

/// Another frame of the same extension as `ctx`, in another tab.
fn sibling(ctx: &CallContext) -> CallContext {
    let FrameSource::Bundle(bundle) = ctx.session.source else {
        panic!("a frame of a stored bundle");
    };
    CallContext {
        db: ctx.db.clone(),
        host: Arc::clone(&ctx.host),
        session: ctx
            .host
            .frames
            .open(ctx.session.extension_id, bundle, "tab-2"),
        device: ctx.device,
        backend_deadline: None,
        emitter: Arc::clone(&ctx.emitter),
    }
}

fn content() -> Vec<u8> {
    (0..102_400u32).map(|i| (i % 251) as u8).collect()
}

/// `film.mp4` of 100 KiB in the granted folder.
fn film(s: &Setup) -> PathBuf {
    let path = s.root.join("film.mp4");
    std::fs::write(&path, content()).unwrap();
    path
}

fn open(ctx: &CallContext, path: &Path) -> Result<Value, BridgeError> {
    call(
        ctx,
        "extension_filesystem_open_stream",
        &json!({ "path": path.to_string_lossy() }),
    )
}

fn close(ctx: &CallContext, id: &str) -> Result<Value, BridgeError> {
    call(
        ctx,
        "extension_filesystem_close_stream",
        &json!({ "streamId": id }),
    )
}

fn read_file(ctx: &CallContext, path: &Path) -> Result<Value, BridgeError> {
    call(
        ctx,
        "extension_filesystem_read_file",
        &json!({ "path": path.to_string_lossy() }),
    )
}

fn code(outcome: &Result<Value, BridgeError>) -> Option<u16> {
    outcome.as_ref().err().map(|error| error.code.as_u16())
}

/// One `GET` of `url` with an optional `Range`: the head as text and the body.
fn fetch(url: &str, range: Option<&str>) -> (String, Vec<u8>) {
    let (host, path) = url
        .strip_prefix("http://")
        .and_then(|rest| rest.split_once('/'))
        .unwrap();
    let range = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
    let mut stream = TcpStream::connect(host).unwrap();
    write!(
        stream,
        "GET /{path} HTTP/1.1\r\nHost: {host}\r\n{range}Connection: close\r\n\r\n"
    )
    .unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    let split = bytes
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map_or(bytes.len(), |i| i + 4);
    (
        String::from_utf8_lossy(&bytes[..split]).into_owned(),
        bytes[split..].to_vec(),
    )
}

fn url_of(answer: &Value) -> String {
    answer["url"].as_str().unwrap().to_owned()
}

fn id_of(answer: &Value) -> String {
    answer["streamId"].as_str().unwrap().to_owned()
}

#[test]
fn a_granted_file_opens_with_its_id_address_size_and_type() {
    let r = rig();
    let ctx = r.s.frame("good-notes-like.xt");
    r.s.grant(&ctx, "read", &r.s.root);
    let answer = open(&ctx, &film(&r.s)).unwrap();
    assert_eq!(answer["size"], 102_400);
    assert_eq!(answer["mimeType"], "video/mp4");
    let (url, id) = (url_of(&answer), id_of(&answer));
    // The address carries the extension's id in front of the token, and the id names the stream.
    let scope = format!("{}/{}/", r.media.origin(), ctx.session.extension_id);
    assert_eq!(url, format!("{scope}{id}"));
    assert!(uuid::Uuid::parse_str(&id).is_ok());
}

#[test]
fn a_name_without_an_ending_is_an_octet_stream() {
    let r = rig();
    let ctx = r.s.frame("good-notes-like.xt");
    r.s.grant(&ctx, "read", &r.s.root);
    let answer = open(&ctx, &r.s.root.join("note.txt")).unwrap();
    assert_eq!(answer["mimeType"], "text/plain; charset=utf-8");
    let bare = r.s.root.join("rom");
    std::fs::write(&bare, b"x").unwrap();
    assert_eq!(
        open(&ctx, &bare).unwrap()["mimeType"],
        "application/octet-stream"
    );
}

#[test]
fn the_last_4_kib_then_the_first_4_kib_are_read_through_the_address() {
    let r = rig();
    let ctx = r.s.frame("good-notes-like.xt");
    r.s.grant(&ctx, "read", &r.s.root);
    let url = url_of(&open(&ctx, &film(&r.s)).unwrap());
    let content = content();
    let (head, body) = fetch(&url, Some("bytes=98304-102399"));
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert_eq!(body, content[98_304..]);
    let (head, body) = fetch(&url, Some("bytes=0-4095"));
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert_eq!(body, content[..4096]);
}

#[test]
fn every_decision_of_read_file_is_the_decision_for_open_stream() {
    let r = rig();
    let s = &r.s;
    let ctx = s.frame("good-notes-like.xt");
    s.grant(&ctx, "read", &s.root);
    std::fs::write(s.root.join("rom"), b"x").unwrap();
    // The link case below exists on unix only; without it `cases` is never changed.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut cases = vec![
        ("granted file", s.root.join("note.txt")),
        ("outside, asks", s.outside.join("secret.txt")),
        ("protected place", s.protected.join("vault.db")),
        ("a folder", s.root.clone()),
        ("missing", s.root.join("missing.txt")),
    ];
    #[cfg(unix)]
    {
        let link = s.root.join("link.txt");
        std::os::unix::fs::symlink(s.outside.join("secret.txt"), &link).unwrap();
        cases.push(("link to outside, checked at its target", link));
    }
    for (label, path) in &cases {
        assert_eq!(
            code(&open(&ctx, path)),
            code(&read_file(&ctx, path)),
            "{label}"
        );
    }
    // A refused path stays refused after the person said no.
    s.remember(&ctx, "read", &s.outside, "denied");
    let secret = s.outside.join("secret.txt");
    assert_eq!(code(&open(&ctx, &secret)), Some(1002));
    assert_eq!(code(&open(&ctx, &secret)), code(&read_file(&ctx, &secret)));
    assert_eq!(code(&open(&ctx, &s.root.join("note.txt"))), None);
}

#[test]
fn a_dialog_choice_allows_the_stream_for_its_own_frame_only() {
    let r = rig();
    let s = &r.s;
    let chosen = s.frame("good-notes-like.xt");
    let other = sibling(&chosen);
    *crate::locks::lock_or_recover(&s.dialogs.choice) = Some(s.outside.clone());
    call(&chosen, "extension_filesystem_select_folder", &json!({})).unwrap();
    let secret = s.outside.join("secret.txt");
    assert!(open(&chosen, &secret).is_ok());
    assert_eq!(code(&open(&other, &secret)), Some(1004));
}

#[test]
fn the_17th_stream_of_a_frame_is_refused_and_closing_one_makes_room() {
    let r = rig();
    let ctx = r.s.frame("good-notes-like.xt");
    r.s.grant(&ctx, "read", &r.s.root);
    let path = film(&r.s);
    let ids: Vec<String> = (0..MAX_OPEN)
        .map(|_| id_of(&open(&ctx, &path).unwrap()))
        .collect();
    assert_eq!(code(&open(&ctx, &path)), Some(7000));
    assert_eq!(r.media.count_tab(&ctx.session.frame), MAX_OPEN);
    close(&ctx, &ids[0]).unwrap();
    assert!(open(&ctx, &path).is_ok());
    // Another frame has its own room.
    let other = sibling(&ctx);
    assert!(open(&other, &path).is_ok());
}

#[test]
fn a_failed_open_leaves_no_address_behind() {
    let r = rig();
    let ctx = r.s.frame("good-notes-like.xt");
    r.s.grant(&ctx, "read", &r.s.root);
    assert!(open(&ctx, &r.s.root.join("missing.mp4")).is_err());
    assert!(open(&ctx, &r.s.root).is_err());
    assert_eq!(r.media.count_tab(&ctx.session.frame), 0);
}

#[cfg(unix)]
#[test]
fn a_link_swapped_in_after_authorization_is_never_opened() {
    let s = setup();
    let authorized = s.root.join("a.txt");
    std::fs::write(&authorized, "authorized").unwrap();
    assert!(open_verified(&authorized).is_ok());
    std::fs::remove_file(&authorized).unwrap();
    std::os::unix::fs::symlink(s.outside.join("secret.txt"), &authorized).unwrap();
    let error = open_verified(&authorized).unwrap_err();
    assert!(
        matches!(
            error.code,
            ExtensionErrorCode::Filesystem | ExtensionErrorCode::PermissionDenied
        ),
        "{error:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_parent_folder_swapped_for_a_link_is_never_followed() {
    let s = setup();
    let folder = s.root.join("inner");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.txt"), "authorized").unwrap();
    std::fs::write(s.outside.join("a.txt"), "elsewhere").unwrap();
    let authorized = folder.join("a.txt");
    // The folder is replaced by a link to another one after the path was authorized.
    std::fs::rename(&folder, s.root.join("moved")).unwrap();
    std::os::unix::fs::symlink(&s.outside, &folder).unwrap();
    assert!(open_verified(&authorized).is_err());
}

#[test]
fn closing_a_stream_belongs_to_its_frame() {
    let r = rig();
    let ctx = r.s.frame("good-notes-like.xt");
    let other = sibling(&ctx);
    r.s.grant(&ctx, "read", &r.s.root);
    let answer = open(&ctx, &film(&r.s)).unwrap();
    let (url, id) = (url_of(&answer), id_of(&answer));
    assert_eq!(code(&close(&other, &id)), Some(1001));
    assert!(fetch(&url, None).0.starts_with("HTTP/1.1 200"));
    assert!(close(&ctx, &id).is_ok());
    assert!(fetch(&url, None).0.starts_with("HTTP/1.1 404"));
    assert_eq!(code(&close(&ctx, &id)), Some(1001));
}

#[test]
fn the_address_works_only_under_the_owners_extension() {
    let r = rig();
    let ctx = r.s.frame("good-notes-like.xt");
    r.s.grant(&ctx, "read", &r.s.root);
    let answer = open(&ctx, &film(&r.s)).unwrap();
    let id = id_of(&answer);
    let origin = r.media.origin();
    let elsewhere = format!("{origin}/{}/{id}", uuid::Uuid::new_v4());
    assert!(fetch(&elsewhere, None).0.starts_with("HTTP/1.1 404"));
    assert!(fetch(&format!("{origin}/{id}"), None)
        .0
        .starts_with("HTTP/1.1 404"));
    assert!(fetch(&url_of(&answer), None).0.starts_with("HTTP/1.1 200"));
}

#[test]
fn closing_the_frame_ends_its_streams_and_frees_its_room() {
    let r = rig();
    let ctx = r.s.frame("good-notes-like.xt");
    r.s.grant(&ctx, "read", &r.s.root);
    let url = url_of(&open(&ctx, &film(&r.s)).unwrap());
    r.s.host
        .fs
        .frame_closed(&ctx.session.frame, ctx.session.extension_id, true);
    assert!(fetch(&url, None).0.starts_with("HTTP/1.1 404"));
    assert_eq!(r.media.count_tab(&ctx.session.frame), 0);
}

#[test]
fn a_revoked_permission_ends_the_stream_it_allowed_and_not_one_a_choice_allowed() {
    let r = rig();
    let s = &r.s;
    let ctx = s.frame("good-notes-like.xt");
    s.grant(&ctx, "read", &s.root);
    *crate::locks::lock_or_recover(&s.dialogs.choice) = Some(s.outside.clone());
    call(&ctx, "extension_filesystem_select_folder", &json!({})).unwrap();
    let allowed = url_of(&open(&ctx, &film(s)).unwrap());
    let chosen = url_of(&open(&ctx, &s.outside.join("secret.txt")).unwrap());

    end_revoked(s);
    assert!(fetch(&allowed, None).0.starts_with("HTTP/1.1 200"));

    s.remember(&ctx, "read", &s.root, "denied");
    end_revoked(s);
    assert!(fetch(&allowed, None).0.starts_with("HTTP/1.1 404"));
    assert!(fetch(&chosen, None).0.starts_with("HTTP/1.1 200"));
}

fn end_revoked(s: &Setup) {
    super::super::end_revoked_watches(&s.vault, &s.host, s.device);
}

#[test]
fn a_released_drive_ends_its_streams_and_frees_their_room() {
    let r = rig();
    let ctx = r.s.frame("good-notes-like.xt");
    r.s.grant(&ctx, "read", &r.s.root);
    let path = film(&r.s);
    let urls: Vec<String> = (0..MAX_OPEN)
        .map(|_| url_of(&open(&ctx, &path).unwrap()))
        .collect();
    assert_eq!(r.media.release_under(&r.s.root), MAX_OPEN);
    assert!(fetch(&urls[0], None).0.starts_with("HTTP/1.1 404"));
    assert!(open(&ctx, &path).is_ok());
}

#[test]
fn read_file_names_open_stream_for_a_file_over_its_limit() {
    let r = rig();
    let ctx = r.s.frame("good-notes-like.xt");
    r.s.grant(&ctx, "read", &r.s.root);
    let id = ctx.session.extension_id;
    let max = ctx
        .db
        .read_blocking(move |q| crate::extensions::sql::exec::limits_of(q, id))
        .unwrap()
        .max_response_bytes;
    let big = r.s.root.join("big.bin");
    std::fs::File::create(&big)
        .unwrap()
        .set_len(max + 1)
        .unwrap();
    let error = read_file(&ctx, &big).unwrap_err();
    assert_eq!(error.code.as_u16(), 7000);
    assert!(error.message.contains("open_stream"), "{}", error.message);
    // The same file is no problem for a stream, whose size is not limited by that answer limit.
    assert_eq!(open(&ctx, &big).unwrap()["size"], max + 1);
}
