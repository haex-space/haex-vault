//! Saving and opening files through dialogs, the scratch folder and the routing of pass files to the wallet or the viewer.

use super::*;

#[test]
fn saving_writes_the_chosen_file_and_lets_the_frame_write_it_again() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let target = s.outside.join("export.txt");
    *lock_or_recover(&s.dialogs.choice) = Some(target.clone());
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

    *lock_or_recover(&s.dialogs.choice) = None;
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
    let path = lock_or_recover(&s.dialogs.opened)[0].clone();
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
        *lock_or_recover(&s.dialogs.passes),
        vec![
            ("Ticket.PKPASS".to_owned(), vec![1, 2]),
            ("ticket".to_owned(), vec![1, 2]),
        ]
    );
    assert!(
        lock_or_recover(&s.dialogs.opened).is_empty(),
        "no system viewer for a pass"
    );
}

#[test]
fn a_pass_file_wallet_refuses_is_reported_as_not_opened() {
    let s = setup();
    *lock_or_recover(&s.dialogs.pass_refused) = true;
    let ctx = s.frame("good-notes-like.xt");
    let opened = call(
        &ctx,
        "extension_filesystem_open_file",
        &json!({ "data": [1], "fileName": "a.pkpass" }),
    )
    .unwrap();
    assert_eq!(opened["success"], false);
    assert!(lock_or_recover(&s.dialogs.opened).is_empty());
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
    assert_eq!(lock_or_recover(&s.dialogs.opened).len(), 1);
    assert!(lock_or_recover(&s.dialogs.passes).is_empty());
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
    assert!(lock_or_recover(&s.dialogs.passes).is_empty());
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn a_folder_dialog_starts_where_the_extension_says_else_where_the_last_folder_was_taken() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let (taken, named) = (s.outside.join("taken"), s.outside.join("named"));
    for folder in [&taken, &named] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let ask = |params: Value| {
        call(&ctx, "extension_filesystem_select_folder", &params).unwrap();
        let asked = lock_or_recover(&s.dialogs.folders_asked);
        let last = asked.last().unwrap();
        assert_eq!(last.asker.as_ref().unwrap().frame, ctx.session.frame);
        last.default_path.clone()
    };
    let path = |p: &std::path::Path| Some(p.to_string_lossy().into_owned());

    assert_eq!(ask(json!({})), None, "nothing remembered yet");
    *lock_or_recover(&s.dialogs.choice) = Some(taken.clone());
    ask(json!({}));
    *lock_or_recover(&s.dialogs.choice) = None;
    assert_eq!(ask(json!({})), path(&taken), "a cancel keeps it");
    assert_eq!(ask(json!({ "defaultPath": named })), path(&named));
    assert_eq!(
        ask(json!({ "defaultPath": s.outside.join("missing") })),
        path(&taken)
    );
    assert_eq!(ask(json!({ "defaultPath": s.protected })), path(&taken));
    // A folder taken for saving counts as well (FR-015).
    *lock_or_recover(&s.dialogs.choice) = Some(named.clone());
    let files = json!({ "files": [{ "fileName": "a.txt", "data": "eA==" }] });
    call(&ctx, "extension_filesystem_save_files", &files).unwrap();
    *lock_or_recover(&s.dialogs.choice) = None;
    assert_eq!(ask(json!({})), path(&named));
    std::fs::remove_dir_all(&named).unwrap();
    assert_eq!(ask(json!({})), None, "the remembered folder is gone");
}
