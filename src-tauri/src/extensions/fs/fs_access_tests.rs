//! Which places an extension may read or write, how checks run at the real target and which places stay closed.

use super::*;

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
    *lock_or_recover(&s.dialogs.choice) = Some(secret.clone());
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

    *lock_or_recover(&s.dialogs.choice) = Some(s.protected.join("vault.db"));
    assert_eq!(
        code(call(&other, "extension_filesystem_select_file", &json!({}))),
        1002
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

#[cfg(unix)]
#[test]
fn removing_or_renaming_a_link_leaves_its_target_alone() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    s.grant(&ctx, "readWrite", &s.root);
    let real = s.root.join("real");
    std::fs::create_dir(&real).unwrap();
    std::fs::write(real.join("kept.txt"), "kept").unwrap();
    let (link, moved) = (s.root.join("shortcut"), s.root.join("moved"));
    std::os::unix::fs::symlink(&real, &link).unwrap();

    let rename = json!({ "from": link.to_string_lossy(), "to": moved.to_string_lossy() });
    call(&ctx, "extension_filesystem_rename", &rename).unwrap();
    assert!(std::fs::symlink_metadata(&moved).unwrap().is_symlink());
    assert!(std::fs::symlink_metadata(&link).is_err());

    let remove = json!({ "path": moved.to_string_lossy(), "recursive": true });
    call(&ctx, "extension_filesystem_remove", &remove).unwrap();
    assert!(std::fs::symlink_metadata(&moved).is_err());
    assert!(real.join("kept.txt").exists());

    // A link that lies outside the granted folder is not the extension's to remove.
    let foreign = s.outside.join("in");
    std::os::unix::fs::symlink(&real, &foreign).unwrap();
    let remove = json!({ "path": foreign.to_string_lossy() });
    assert_eq!(
        code(call(&ctx, "extension_filesystem_remove", &remove)),
        1004
    );
    assert!(std::fs::symlink_metadata(&foreign).is_ok());
}
