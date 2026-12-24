//! That a watch belongs to its extension and that watches and dialog choices end with their frame.

use super::*;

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
        let events = lock_or_recover(&s.recorded.0).clone();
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
    assert!(lock_or_recover(&s.recorded.0)
        .iter()
        .all(|e| e["frame"] != minimal.session.frame));

    call(&notes, "extension_filesystem_unwatch", &asked).unwrap();
    assert_eq!(
        call(&notes, "extension_filesystem_is_watching", &asked).unwrap(),
        json!(false)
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
    *lock_or_recover(&s.dialogs.choice) = Some(s.outside.clone());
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
