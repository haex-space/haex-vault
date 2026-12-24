//! Saving several files into a chosen folder: naming, limits, protected places and cancellation.

use super::*;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn saving_files_puts_each_one_in_the_chosen_folder_without_packing_them() {
    let s = setup();
    let folder = s.outside.join("downloads");
    std::fs::create_dir_all(&folder).unwrap();
    *lock_or_recover(&s.dialogs.choice) = Some(folder.clone());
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
    *lock_or_recover(&s.dialogs.choice) = Some(folder.clone());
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
    *lock_or_recover(&s.dialogs.choice) = Some(folder.clone());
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

    *lock_or_recover(&s.dialogs.choice) = None;
    assert_eq!(
        save_files(&ctx, json!([{ "fileName": "a.txt", "data": b64(b"x") }])).unwrap(),
        Value::Null
    );
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn saving_files_refuses_the_protected_places_of_haex_vault() {
    let s = setup();
    *lock_or_recover(&s.dialogs.choice) = Some(s.protected.clone());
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
    *lock_or_recover(&s.dialogs.choice) = Some(s.root.clone());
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
    *lock_or_recover(&s.dialogs.choice) = Some(folder.clone());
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
    *lock_or_recover(&s.dialogs.choice) = Some(folder.clone());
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
    *lock_or_recover(&s.dialogs.choice) = Some(folder.clone());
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
