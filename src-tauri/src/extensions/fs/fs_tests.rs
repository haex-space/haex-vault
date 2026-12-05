// The tests set permissions and read files directly.
#![allow(clippy::disallowed_methods)]

use std::path::Path;
// Only the folder-watch tests wait on a deadline, and they do not exist on mobile.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::time::{Duration, Instant};

// Only the save-files tests encode data, and they do not exist on mobile.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use base64::Engine;
use serde_json::Value;

use super::test_support::setup;
use super::*;
use crate::extensions::bridge::dispatch::{call, Emit};

fn code(outcome: Result<Value, BridgeError>) -> u16 {
    outcome.unwrap_err().code.as_u16()
}

fn read(ctx: &CallContext, path: &Path) -> Result<Value, BridgeError> {
    call(
        ctx,
        "extension_filesystem_read_file",
        &json!({ "path": path.to_string_lossy() }),
    )
}

#[test]
fn a_granted_folder_reads_writing_needs_read_write_and_the_rest_asks() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    s.grant(&ctx, "read", &s.root);

    assert_eq!(
        read(&ctx, &s.root.join("note.txt")).unwrap(),
        json!("aW5zaWRl")
    );
    let write = json!({ "path": s.root.join("new.txt").to_string_lossy(), "data": "eA==" });
    assert_eq!(
        code(call(&ctx, "extension_filesystem_write_file", &write)),
        1004
    );
    assert_eq!(code(read(&ctx, &s.outside.join("secret.txt"))), 1004);

    s.grant(&ctx, "readWrite", &s.root);
    call(&ctx, "extension_filesystem_write_file", &write).unwrap();
    assert_eq!(
        std::fs::read_to_string(s.root.join("new.txt")).unwrap(),
        "x"
    );
    let listed = call(
        &ctx,
        "extension_filesystem_read_dir",
        &json!({ "path": s.root.to_string_lossy() }),
    )
    .unwrap();
    assert!(listed
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["name"] == "note.txt"));
}

#[test]
fn every_check_runs_at_the_real_target() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    s.grant(&ctx, "read", &s.root);
    let up = format!("{}/../outside/secret.txt", s.root.display());
    assert_eq!(
        code(call(
            &ctx,
            "extension_filesystem_read_file",
            &json!({ "path": up })
        )),
        1004
    );
    let spelled = format!("{}//./note.txt", s.root.display());
    assert!(call(
        &ctx,
        "extension_filesystem_read_file",
        &json!({ "path": spelled })
    )
    .is_ok());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&s.outside, s.root.join("door")).unwrap();
        assert_eq!(
            code(read(&ctx, &s.root.join("door").join("secret.txt"))),
            1004
        );
    }
}

#[test]
fn haexs_own_places_stay_closed_even_under_a_granted_parent() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    s.grant(&ctx, "readWrite", &s.root);
    assert_eq!(code(read(&ctx, &s.protected.join("vault.db"))), 1002);
    let remove = json!({ "path": s.root.to_string_lossy(), "recursive": true });
    assert_eq!(
        code(call(&ctx, "extension_filesystem_remove", &remove)),
        1002
    );
    assert!(s.protected.join("vault.db").exists());
    let check = call(
        &ctx,
        "extension_permissions_check_filesystem",
        &json!({ "path": s.protected.join("vault.db").to_string_lossy(), "operation": "read" }),
    )
    .unwrap();
    assert_eq!(check["status"], "denied");
}

#[test]
fn a_dialog_choice_holds_for_its_frame_only_and_ends_with_it() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let other = CallContext {
        session: s
            .host
            .frames
            .open(ctx.session.extension_id, uuid::Uuid::new_v4(), "tab-2"),
        db: s.vault.clone(),
        host: Arc::clone(&s.host),
        device: s.device,
        backend_deadline: None,
        emitter: Arc::clone(&s.recorded) as Arc<dyn Emit>,
    };
    let secret = s.outside.join("secret.txt");
    *lock(&s.dialogs.choice) = Some(secret.clone());
    let chosen = call(&ctx, "extension_filesystem_select_file", &json!({})).unwrap();
    assert_eq!(chosen, json!([secret.to_string_lossy()]));
    assert_eq!(read(&ctx, &secret).unwrap(), json!("b3V0c2lkZQ=="));
    assert_eq!(code(read(&other, &secret)), 1004, "another frame");
    let write = json!({ "path": secret.to_string_lossy(), "data": "eA==" });
    assert_eq!(
        code(call(&ctx, "extension_filesystem_write_file", &write)),
        1004,
        "opening allows reading only"
    );

    s.host
        .fs
        .frame_closed(&ctx.session.frame, ctx.session.extension_id, false);
    assert_eq!(code(read(&ctx, &secret)), 1004, "the frame is gone");

    *lock(&s.dialogs.choice) = Some(s.protected.join("vault.db"));
    assert_eq!(
        code(call(&other, "extension_filesystem_select_file", &json!({}))),
        1002
    );
}

#[test]
fn saving_writes_the_chosen_file_and_lets_the_frame_write_it_again() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let target = s.outside.join("export.txt");
    *lock(&s.dialogs.choice) = Some(target.clone());
    let saved = call(
        &ctx,
        "extension_filesystem_save_file",
        &json!({ "data": [104, 105] }),
    )
    .unwrap();
    assert_eq!(saved["success"], true);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "hi");
    let again = json!({ "path": target.to_string_lossy(), "data": "eA==" });
    call(&ctx, "extension_filesystem_write_file", &again).unwrap();

    *lock(&s.dialogs.choice) = None;
    assert_eq!(
        call(
            &ctx,
            "extension_filesystem_save_file",
            &json!({ "data": [] })
        )
        .unwrap(),
        Value::Null,
        "cancelled"
    );
}

#[test]
fn opening_a_file_uses_only_its_name_in_haexs_scratch_folder() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let opened = call(
        &ctx,
        "extension_filesystem_open_file",
        &json!({ "data": [1, 2], "fileName": "../../escape.txt" }),
    )
    .unwrap();
    assert_eq!(opened["success"], true);
    let path = lock(&s.dialogs.opened)[0].clone();
    assert_eq!(path.file_name().unwrap(), "escape.txt");
    assert_eq!(path.parent().unwrap().parent().unwrap(), s.scratch);
}

#[test]
fn a_pass_file_goes_to_wallet_and_not_to_the_system_viewer() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let open = |name: &str, mime: Option<&str>| {
        call(
            &ctx,
            "extension_filesystem_open_file",
            &json!({ "data": [1, 2], "fileName": name, "mimeType": mime }),
        )
    };
    assert_eq!(open("Ticket.PKPASS", None).unwrap()["success"], true);
    assert_eq!(
        open("../ticket", Some("application/vnd.apple.pkpass")).unwrap()["success"],
        true
    );
    assert_eq!(
        *lock(&s.dialogs.passes),
        vec![
            ("Ticket.PKPASS".to_owned(), vec![1, 2]),
            ("ticket".to_owned(), vec![1, 2]),
        ]
    );
    assert!(
        lock(&s.dialogs.opened).is_empty(),
        "no system viewer for a pass"
    );
}

#[test]
fn a_pass_file_wallet_refuses_is_reported_as_not_opened() {
    let s = setup();
    *lock(&s.dialogs.pass_refused) = true;
    let ctx = s.frame("good-notes-like.xt");
    let opened = call(
        &ctx,
        "extension_filesystem_open_file",
        &json!({ "data": [1], "fileName": "a.pkpass" }),
    )
    .unwrap();
    assert_eq!(opened["success"], false);
    assert!(lock(&s.dialogs.opened).is_empty());
}

#[test]
fn a_file_that_is_no_pass_goes_to_the_viewer_and_not_to_wallet() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let opened = call(
        &ctx,
        "extension_filesystem_open_file",
        &json!({ "data": [1], "fileName": "notes.txt", "mimeType": "text/plain" }),
    )
    .unwrap();
    assert_eq!(opened["success"], true);
    assert_eq!(lock(&s.dialogs.opened).len(), 1);
    assert!(lock(&s.dialogs.passes).is_empty());
}

#[test]
fn a_pass_without_a_file_name_is_refused_and_not_offered() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let refused = call(
        &ctx,
        "extension_filesystem_open_file",
        &json!({ "data": [1], "fileName": "..", "mimeType": "application/vnd.apple.pkpass" }),
    );
    assert_eq!(code(refused), 3001);
    assert!(lock(&s.dialogs.passes).is_empty());
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn a_watch_belongs_to_its_extension_and_reports_only_to_its_frames() {
    let s = setup();
    let notes = s.frame("good-notes-like.xt");
    let minimal = s.frame("good-minimal.xt");
    s.grant(&notes, "read", &s.root);
    // Not the granted folder itself: it holds one of haex-vault's places, and a watch reaches the tree.
    let watched = s.root.join("watched");
    std::fs::create_dir(&watched).unwrap();
    let holding = json!({ "ruleId": "r0", "path": s.root.to_string_lossy() });
    assert_eq!(
        code(call(&notes, "extension_filesystem_watch", &holding)),
        1002
    );
    let watch = json!({ "ruleId": "r1", "path": watched.to_string_lossy() });
    call(&notes, "extension_filesystem_watch", &watch).unwrap();
    let asked = json!({ "ruleId": "r1" });
    assert_eq!(
        call(&minimal, "extension_filesystem_is_watching", &asked).unwrap(),
        json!(false)
    );
    call(&minimal, "extension_filesystem_unwatch", &asked).unwrap();
    assert_eq!(
        call(&notes, "extension_filesystem_is_watching", &asked).unwrap(),
        json!(true)
    );

    std::fs::write(watched.join("changed.txt"), "x").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let heard = loop {
        let events = lock(&s.recorded.0).clone();
        if let Some(event) = events
            .iter()
            .find(|e| e["data"]["path"] == "changed.txt")
            .cloned()
        {
            break event;
        }
        assert!(Instant::now() < deadline, "no change reported");
        std::thread::park_timeout(Duration::from_millis(50));
    };
    assert_eq!(heard["frame"], notes.session.frame);
    assert_eq!(heard["type"], "filesync:file-changed");
    assert_eq!(heard["data"]["ruleId"], "r1");
    assert!(lock(&s.recorded.0)
        .iter()
        .all(|e| e["frame"] != minimal.session.frame));

    call(&notes, "extension_filesystem_unwatch", &asked).unwrap();
    assert_eq!(
        call(&notes, "extension_filesystem_is_watching", &asked).unwrap(),
        json!(false)
    );
}

#[test]
fn known_places_are_named_and_still_need_a_permission() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let known = call(&ctx, "extension_filesystem_known_paths", &Value::Null).unwrap();
    let home = known["home"].as_str().unwrap().to_owned();
    assert_eq!(
        code(read(&ctx, &Path::new(&home).join("outside/secret.txt"))),
        1004
    );
}

#[test]
fn the_viewer_opens_documents_and_media_but_no_programs_or_pages() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let open = |name: &str| {
        call(
            &ctx,
            "extension_filesystem_open_file",
            &json!({ "data": [1], "fileName": name }),
        )
    };
    for name in ["report.PDF", "photo.jpeg", "talk.mp4"] {
        assert_eq!(open(name).unwrap()["success"], true, "{name}");
    }
    let validation = ExtensionErrorCode::Validation.as_u16();
    for name in [
        "setup.exe",
        "run.bat",
        "start.desktop",
        "page.html",
        "drawing.svg",
        "macro.docm",
        "no-extension",
        "report.pdf.",
        "report.bat:x.pdf",
    ] {
        assert_eq!(code(open(name)), validation, "{name}");
    }
    assert_eq!(lock(&s.dialogs.opened).len(), 3);
}

#[test]
fn the_viewer_takes_its_ending_from_the_type_when_the_name_has_none() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let open = |name: &str, mime: &str| {
        call(
            &ctx,
            "extension_filesystem_open_file",
            &json!({ "data": [1], "fileName": name, "mimeType": mime }),
        )
    };
    for (name, mime) in [
        ("scan", "application/pdf"),
        ("photo", "image/jpeg"),
        ("notes", "text/plain; charset=utf-8"),
        ("server.log", "application/octet-stream"),
        // A viewable ending of the name stays as it is.
        ("report.pdf", "application/octet-stream"),
        // A name with a foreign ending gets the type's ending after it, so the system never
        // sees `.bin` as the ending.
        ("report.bin", "application/pdf"),
        // The type is matched without regard to case; a trailing dot is dropped.
        ("upper", "Application/PDF"),
        ("report.", "application/pdf"),
    ] {
        assert_eq!(open(name, mime).unwrap()["success"], true, "{name}");
    }
    let opened: Vec<String> = lock(&s.dialogs.opened)
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        opened,
        [
            "scan.pdf",
            "photo.jpg",
            "notes.txt",
            "server.log",
            "report.pdf",
            "report.bin.pdf",
            "upper.pdf",
            "report.pdf",
        ]
    );

    let validation = ExtensionErrorCode::Validation.as_u16();
    assert_eq!(code(open("page", "text/html")), validation);
    assert_eq!(code(open("image", "image/svg+xml")), validation);
    assert_eq!(code(open("blob", "application/octet-stream")), validation);
    assert_eq!(code(open("tool", "application/x-msdownload")), validation);
    assert_eq!(code(open("evil:x", "application/pdf")), validation);
}

#[test]
fn reading_takes_only_regular_files() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    s.grant(&ctx, "read", &s.root);
    assert_eq!(
        code(read(&ctx, &s.root)),
        ExtensionErrorCode::Validation.as_u16()
    );
}

#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_link_nobody_checked() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    s.grant(&ctx, "readWrite", &s.root);
    // A broken link inside the granted folder that points into one of haex-vault's places.
    std::os::unix::fs::symlink(s.protected.join("new.db"), s.root.join("dangling")).unwrap();
    let write = json!({ "path": s.root.join("dangling").to_string_lossy(), "data": "eA==" });
    assert!(call(&ctx, "extension_filesystem_write_file", &write).is_err());
    assert!(!s.protected.join("new.db").exists());

    // A link already lying in a copy's destination that leads into one of haex-vault's places.
    let (from, to) = (s.root.join("from"), s.root.join("to"));
    std::fs::create_dir_all(from.join("inner")).unwrap();
    std::fs::write(from.join("inner").join("vault.db"), "overwritten").unwrap();
    std::fs::create_dir(&to).unwrap();
    std::os::unix::fs::symlink(&s.protected, to.join("inner")).unwrap();
    let copy = json!({ "from": from.to_string_lossy(), "to": to.to_string_lossy() });
    assert!(call(&ctx, "extension_filesystem_copy", &copy).is_err());
    assert_eq!(
        std::fs::read_to_string(s.protected.join("vault.db")).unwrap(),
        "vault"
    );
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn a_watch_a_dialog_choice_allowed_ends_with_its_frame() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let _other = s
        .host
        .frames
        .open(ctx.session.extension_id, Uuid::new_v4(), "tab-2");
    *lock(&s.dialogs.choice) = Some(s.outside.clone());
    call(&ctx, "extension_filesystem_select_folder", &json!({})).unwrap();
    let watch = json!({ "ruleId": "chosen", "path": s.outside.to_string_lossy() });
    call(&ctx, "extension_filesystem_watch", &watch).unwrap();
    assert!(s
        .host
        .fs
        .watches
        .running(ctx.session.extension_id, "chosen"));

    // Another frame of the extension stays open, so only the choice's own watch ends.
    s.host
        .fs
        .frame_closed(&ctx.session.frame, ctx.session.extension_id, false);
    assert!(!s
        .host
        .fs
        .watches
        .running(ctx.session.extension_id, "chosen"));
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn save_files(ctx: &CallContext, files: Value) -> Result<Value, BridgeError> {
    call(
        ctx,
        "extension_filesystem_save_files",
        &json!({ "files": files }),
    )
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn b64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn saving_files_puts_each_one_in_the_chosen_folder_without_packing_them() {
    let s = setup();
    let folder = s.outside.join("downloads");
    std::fs::create_dir_all(&folder).unwrap();
    *lock(&s.dialogs.choice) = Some(folder.clone());
    let ctx = s.frame("good-notes-like.xt");

    let saved = save_files(
        &ctx,
        json!([
            { "fileName": "a.txt", "data": b64(b"eins") },
            { "fileName": "b.pdf", "data": b64(b"zwei") },
        ]),
    )
    .unwrap();

    assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(), b"eins");
    assert_eq!(std::fs::read(folder.join("b.pdf")).unwrap(), b"zwei");
    assert_eq!(saved["saved"].as_array().unwrap().len(), 2);
    assert_eq!(saved["failed"], json!([]));
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2, "no archive");
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn saving_files_never_overwrites_and_numbers_equal_names_whatever_their_case() {
    let s = setup();
    let folder = s.outside.join("downloads");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.txt"), "alt").unwrap();
    *lock(&s.dialogs.choice) = Some(folder.clone());
    let ctx = s.frame("good-notes-like.xt");

    let saved = save_files(
        &ctx,
        json!([
            { "fileName": "a.txt", "data": b64(b"neu1") },
            { "fileName": "A.TXT", "data": b64(b"neu2") },
            { "fileName": "../../b.txt", "data": b64(b"b") },
        ]),
    )
    .unwrap();

    assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(), b"alt");
    assert_eq!(std::fs::read(folder.join("a (2).txt")).unwrap(), b"neu1");
    assert_eq!(std::fs::read(folder.join("A (3).TXT")).unwrap(), b"neu2");
    assert_eq!(std::fs::read(folder.join("b.txt")).unwrap(), b"b");
    let names: Vec<_> = saved["saved"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["fileName"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["a (2).txt", "A (3).TXT", "b.txt"]);
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn saving_files_writes_nothing_when_one_entry_is_invalid_or_the_user_cancels() {
    let s = setup();
    let folder = s.outside.join("downloads");
    std::fs::create_dir_all(&folder).unwrap();
    *lock(&s.dialogs.choice) = Some(folder.clone());
    let ctx = s.frame("good-notes-like.xt");
    let validation = ExtensionErrorCode::Validation.as_u16();

    assert_eq!(
        code(save_files(
            &ctx,
            json!([
                { "fileName": "a.txt", "data": b64(b"x") },
                { "fileName": "b.txt", "data": "***" },
            ])
        )),
        validation
    );
    assert_eq!(code(save_files(&ctx, json!([]))), validation);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);

    *lock(&s.dialogs.choice) = None;
    assert_eq!(
        save_files(&ctx, json!([{ "fileName": "a.txt", "data": b64(b"x") }])).unwrap(),
        Value::Null
    );
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn saving_files_refuses_the_protected_places_of_haex_vault() {
    let s = setup();
    *lock(&s.dialogs.choice) = Some(s.protected.clone());
    let ctx = s.frame("good-notes-like.xt");
    assert_eq!(
        code(save_files(
            &ctx,
            json!([{ "fileName": "a.txt", "data": b64(b"x") }])
        )),
        1002
    );
    assert!(!s.protected.join("a.txt").exists());
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn saving_files_may_fill_a_folder_that_holds_a_protected_place() {
    let s = setup();
    *lock(&s.dialogs.choice) = Some(s.root.clone());
    let ctx = s.frame("good-notes-like.xt");
    save_files(&ctx, json!([{ "fileName": "a.txt", "data": b64(b"x") }])).unwrap();
    assert_eq!(std::fs::read(s.root.join("a.txt")).unwrap(), b"x");
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn saving_files_takes_one_to_two_hundred_entries() {
    let s = setup();
    let folder = s.outside.join("downloads");
    std::fs::create_dir_all(&folder).unwrap();
    *lock(&s.dialogs.choice) = Some(folder.clone());
    let ctx = s.frame("good-notes-like.xt");
    let entries = |count: usize| {
        Value::Array(
            (0..count)
                .map(|n| json!({ "fileName": format!("f{n}.txt"), "data": b64(b"x") }))
                .collect(),
        )
    };

    assert_eq!(
        code(save_files(&ctx, entries(201))),
        ExtensionErrorCode::Validation.as_u16()
    );
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    let saved = save_files(&ctx, entries(200)).unwrap();
    assert_eq!(saved["saved"].as_array().unwrap().len(), 200);
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn saving_files_holds_each_file_to_the_limit_of_the_extension() {
    let s = setup();
    let folder = s.outside.join("downloads");
    std::fs::create_dir_all(&folder).unwrap();
    *lock(&s.dialogs.choice) = Some(folder.clone());
    let ctx = s.frame("good-notes-like.xt");
    let id = ctx.session.extension_id.to_string();
    ctx.db
        .write_blocking(move |tx| {
            tx.execute(
                "UPDATE extension_limits SET max_response_bytes = 8 WHERE extension_id = ?1",
                &[&id],
            )?;
            Ok(())
        })
        .unwrap();
    let limit = ExtensionErrorCode::LimitExceeded.as_u16();
    let entry = |data: &[u8]| json!([{ "fileName": "a.txt", "data": b64(data) }]);

    // Too long to be decoded at all, and short enough to be decoded and counted.
    assert_eq!(code(save_files(&ctx, entry(&[1; 12]))), limit);
    assert_eq!(code(save_files(&ctx, entry(&[1; 9]))), limit);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    save_files(&ctx, entry(&[1; 8])).unwrap();
    assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(), [1; 8]);
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn saving_files_cleans_the_names_it_writes() {
    let s = setup();
    let folder = s.outside.join("downloads");
    std::fs::create_dir_all(&folder).unwrap();
    *lock(&s.dialogs.choice) = Some(folder.clone());
    let ctx = s.frame("good-notes-like.xt");

    let saved = save_files(
        &ctx,
        json!([
            { "fileName": ".bashrc", "data": b64(b"x") },
            { "fileName": "CON.txt", "data": b64(b"y") },
        ]),
    )
    .unwrap();

    assert_eq!(std::fs::read(folder.join("_.bashrc")).unwrap(), b"x");
    assert_eq!(std::fs::read(folder.join("_CON.txt")).unwrap(), b"y");
    assert!(!folder.join(".bashrc").exists());
    assert_eq!(saved["failed"], json!([]));
}
