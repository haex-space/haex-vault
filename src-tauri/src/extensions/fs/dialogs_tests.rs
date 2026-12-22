//! The open and save dialogs with a chosen document that has no path (spec 043 FR-022: Android
//! hands a `content://` address): the frame reads and writes exactly that document and never sees
//! a path.

use crate::extensions::fs::dialogs::names::MAX_NAME_BYTES;
use crate::extensions::fs::dialogs::names::MAX_SAVE_TOTAL_BYTES;
use crate::extensions::fs::dialogs::viewer::is_pass;
use crate::extensions::fs::dialogs::viewer::viewable_extension;
use crate::extensions::fs::dialogs::viewer::VIEWABLE;
use std::sync::Arc;

use serde_json::json;

use crate::extensions::bridge::dispatch::Emit;

use super::super::ops;
use super::super::test_support::setup;
use super::*;
use crate::locks::lock_or_recover;

const ADDRESS: &str = "content://provider/Bericht.txt";

#[test]
fn an_opened_document_is_read_through_its_address_and_only_by_its_frame() {
    let s = setup();
    std::fs::write(s.documents.join("Bericht.txt"), "vom Anbieter").unwrap();
    *lock_or_recover(&s.dialogs.document) = Some(ADDRESS.to_string());
    let frame = s.frame("good-notes-like.xt");

    let chosen = select_file(&frame, &json!({})).unwrap();
    assert_eq!(
        chosen,
        json!([ADDRESS]),
        "the frame gets the address, no path"
    );

    let content = ops::read_file(&frame, &json!({ "path": ADDRESS })).unwrap();
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(content.as_str().unwrap())
        .unwrap();
    assert_eq!(decoded, b"vom Anbieter");
    assert_eq!(
        ops::exists(&frame, &json!({ "path": ADDRESS })).unwrap(),
        json!(true)
    );

    // Opened for reading only.
    assert!(ops::write_file(&frame, &json!({ "path": ADDRESS, "data": "eA==" })).is_err());
    // Another frame of the same extension did not choose it.
    let other = CallContext {
        session: s
            .host
            .frames
            .open(frame.session.extension_id, uuid::Uuid::new_v4(), "tab-2"),
        db: s.vault.clone(),
        host: Arc::clone(&s.host),
        device: s.device,
        backend_deadline: None,
        emitter: Arc::clone(&s.recorded) as Arc<dyn Emit>,
    };
    assert!(ops::read_file(&other, &json!({ "path": ADDRESS })).is_err());
}

#[test]
fn a_saved_document_is_written_through_its_address_and_stays_writable_for_the_frame() {
    let s = setup();
    *lock_or_recover(&s.dialogs.document) = Some(ADDRESS.to_string());
    let frame = s.frame("good-notes-like.xt");

    let saved = save_file(&frame, &json!({ "data": [104, 105] })).unwrap();
    assert_eq!(saved, json!({ "path": ADDRESS, "success": true }));
    assert_eq!(
        std::fs::read(s.documents.join("Bericht.txt")).unwrap(),
        b"hi"
    );

    ops::write_file(&frame, &json!({ "path": ADDRESS, "data": "bmV1" })).unwrap();
    assert_eq!(
        std::fs::read(s.documents.join("Bericht.txt")).unwrap(),
        b"neu"
    );
}

#[test]
fn the_choice_of_a_document_ends_with_its_frame() {
    let s = setup();
    std::fs::write(s.documents.join("Bericht.txt"), "x").unwrap();
    *lock_or_recover(&s.dialogs.document) = Some(ADDRESS.to_string());
    let frame = s.frame("good-notes-like.xt");
    select_file(&frame, &json!({})).unwrap();

    s.host
        .fs
        .frame_closed(&frame.session.frame, frame.session.extension_id, true);

    assert!(ops::read_file(&frame, &json!({ "path": ADDRESS })).is_err());
}

#[test]
fn a_chosen_document_that_is_gone_no_longer_exists() {
    let s = setup();
    std::fs::write(s.documents.join("Bericht.txt"), "x").unwrap();
    *lock_or_recover(&s.dialogs.document) = Some(ADDRESS.to_string());
    let frame = s.frame("good-notes-like.xt");
    select_file(&frame, &json!({})).unwrap();

    std::fs::remove_file(s.documents.join("Bericht.txt")).unwrap();

    assert_eq!(
        ops::exists(&frame, &json!({ "path": ADDRESS })).unwrap(),
        json!(false)
    );
}

#[test]
fn every_ending_taken_from_a_type_is_one_the_viewer_opens() {
    for mime in [
        "application/pdf",
        "text/plain",
        "text/markdown",
        "text/csv",
        "text/tab-separated-values",
        "application/json",
        "text/calendar",
        "text/vcard",
        "text/x-vcard",
        "application/epub+zip",
        "application/vnd.oasis.opendocument.text",
        "application/vnd.oasis.opendocument.spreadsheet",
        "application/vnd.oasis.opendocument.presentation",
        "application/vnd.oasis.opendocument.graphics",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "image/png",
        "image/jpeg",
        "image/gif",
        "image/webp",
        "image/bmp",
        "image/tiff",
        "image/heic",
        "image/avif",
        "audio/mpeg",
        "audio/mp4",
        "audio/ogg",
        "audio/wav",
        "audio/x-wav",
        "audio/flac",
        "video/mp4",
        "video/webm",
        "video/quicktime",
        "video/x-matroska",
    ] {
        let extension = viewable_extension(mime).unwrap_or_else(|| panic!("{mime} has no ending"));
        assert!(VIEWABLE.contains(&extension), "{mime} gives {extension}");
    }
}

#[test]
fn a_pass_is_known_by_its_ending_or_its_type() {
    assert!(is_pass(
        "ticket",
        Some("Application/Vnd.Apple.Pkpass; charset=binary")
    ));
    assert!(is_pass("x.PKPASS", Some("text/plain")));
    assert!(!is_pass("a.pdf", Some("application/pdf")));
    assert!(!is_pass("ticket", None));
}

#[test]
fn a_free_name_keeps_the_name_and_numbers_a_taken_one() {
    let taken = |taken: &'static [&'static str]| move |name: &str| taken.contains(&name);
    assert_eq!(free_name("a.txt", taken(&[])), "a.txt");
    assert_eq!(free_name("a.txt", taken(&["a.txt"])), "a (2).txt");
    assert_eq!(
        free_name("a.txt", taken(&["a.txt", "a (2).txt"])),
        "a (3).txt"
    );
    assert_eq!(free_name("archive", taken(&["archive"])), "archive (2)");
    assert_eq!(free_name("x.tar.gz", taken(&["x.tar.gz"])), "x.tar (2).gz");
}

#[test]
fn a_saved_name_is_a_plain_file_name() {
    assert_eq!(safe_name("../../x.txt").as_deref(), Some("x.txt"));
    assert_eq!(
        safe_name("Rechnung 12:30.pdf").as_deref(),
        Some("Rechnung 12_30.pdf")
    );
    assert_eq!(safe_name("a\u{0007}b.txt").as_deref(), Some("a_b.txt"));
    assert_eq!(safe_name("name. ").as_deref(), Some("name"));
    assert_eq!(safe_name(".."), None);
    assert_eq!(safe_name(""), None);
}

#[test]
fn a_saved_name_holds_no_character_a_system_refuses_or_that_reorders_text() {
    #[cfg(not(windows))]
    assert_eq!(
        safe_name("a<b>c\"d|e?f*g\\h.txt").as_deref(),
        Some("a_b_c_d_e_f_g_h.txt")
    );
    #[cfg(windows)]
    assert_eq!(safe_name("a<b>c\"d|e?f*g\\h.txt").as_deref(), Some("h.txt"));
    assert_eq!(
        safe_name("fdp.\u{202E}gpj.exe").as_deref(),
        Some("fdp._gpj.exe")
    );
    assert_eq!(
        safe_name("a\u{200E}b\u{200F}c\u{2066}d\u{2069}e").as_deref(),
        Some("a_b_c_d_e")
    );
}

#[test]
fn a_saved_name_is_never_a_device_of_windows_or_a_hidden_file() {
    for name in [
        "CON",
        "con.txt",
        "NUL.tar.gz",
        "Aux",
        "PRN.",
        "COM1",
        "lpt9.pdf",
    ] {
        let cleaned = safe_name(name).unwrap();
        assert!(cleaned.starts_with('_'), "{name} -> {cleaned}");
    }
    assert_eq!(safe_name("CON.txt").as_deref(), Some("_CON.txt"));
    for name in ["COM0", "COM10", "CONSOLE.txt", "console", "LPT"] {
        assert_eq!(safe_name(name).as_deref(), Some(name), "{name}");
    }
    assert_eq!(safe_name(".bashrc").as_deref(), Some("_.bashrc"));
    assert_eq!(safe_name("dir/.profile").as_deref(), Some("_.profile"));
    assert_eq!(safe_name("...").as_deref(), None);
}

#[test]
fn a_long_saved_name_is_cut_in_its_stem_and_keeps_its_ending() {
    let long = format!("{}.txt", "x".repeat(300));
    let cut = safe_name(&long).unwrap();
    assert_eq!(cut.len(), MAX_NAME_BYTES);
    assert!(cut.ends_with(".txt"));

    let wide = format!("{}.pdf", "\u{e4}".repeat(300));
    let cut = safe_name(&wide).unwrap();
    assert!(cut.len() <= MAX_NAME_BYTES);
    assert!(cut.ends_with(".pdf"));
    assert!(cut.starts_with('\u{e4}'));

    let no_ending = safe_name(&"y".repeat(300)).unwrap();
    assert_eq!(no_ending.len(), MAX_NAME_BYTES);

    let odd_ending = safe_name(&format!("a.{}", "e".repeat(300))).unwrap();
    assert!(odd_ending.len() <= MAX_NAME_BYTES);

    assert_eq!(safe_name("short.txt").as_deref(), Some("short.txt"));
}

#[test]
fn the_budget_of_a_call_ends_at_its_limit() {
    assert_eq!(within_budget(0, 10), Some(10));
    assert_eq!(
        within_budget(MAX_SAVE_TOTAL_BYTES - 1, 1),
        Some(MAX_SAVE_TOTAL_BYTES)
    );
    assert_eq!(within_budget(MAX_SAVE_TOTAL_BYTES, 1), None);
    assert_eq!(within_budget(usize::MAX, 1), None);
}

#[test]
fn a_new_file_never_touches_an_existing_one_and_a_failed_write_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let taken = dir.path().join("a.txt");
    std::fs::write(&taken, "alt").unwrap();
    assert!(write_new(&taken, b"neu").is_err());
    assert_eq!(std::fs::read(&taken).unwrap(), b"alt");

    let fresh = dir.path().join("b.txt");
    write_new(&fresh, b"neu").unwrap();
    assert_eq!(std::fs::read(&fresh).unwrap(), b"neu");

    let missing = dir.path().join("none").join("c.txt");
    assert!(write_new(&missing, b"x").is_err());
    assert!(!missing.exists());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}
