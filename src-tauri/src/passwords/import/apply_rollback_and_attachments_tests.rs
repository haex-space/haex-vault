//! Fatal errors and cancels leave nothing behind, and attachments arrive in their own writes.

use super::*;

#[tokio::test]
async fn a_fatal_error_at_the_fifth_entry_leaves_no_row_in_any_table() {
    let (_dir, db, vault_db) = vault();
    let before = counts(&db);
    let inject = failing_at(Step::Item(4));
    let run = import(
        &vault_db,
        bitwarden(),
        &ExistingKeys::new(),
        OnDuplicate::Create,
        None,
        Some(&inject),
    )
    .await;
    assert!(run.result.is_err());
    assert_eq!(counts(&db), before, "every table is as it was");
    assert!(run.events.iter().any(|p| p.phase == Phase::Rollback));
}

#[tokio::test]
async fn a_fatal_error_at_an_attachment_leaves_no_row_in_any_table_binaries_and_tags_included() {
    let (_dir, db, vault_db) = vault();
    let before = counts(&db);
    let inject = failing_at(Step::Attachment(2));
    let run = import(
        &vault_db,
        with_attachments(),
        &ExistingKeys::new(),
        OnDuplicate::Create,
        None,
        Some(&inject),
    )
    .await;
    assert!(run.result.is_err());
    assert_eq!(counts(&db), before);
}

#[tokio::test]
async fn a_cancel_does_the_same() {
    let (_dir, db, vault_db) = vault();
    let before = counts(&db);
    let run = import(
        &vault_db,
        bitwarden(),
        &ExistingKeys::new(),
        OnDuplicate::Create,
        Some(3),
        None,
    )
    .await;
    match run.result {
        Err(HaexError::PasswordsImportFailed { reason }) => assert_eq!(reason, "cancelled"),
        other => panic!("expected a cancel, got {other:?}"),
    }
    assert_eq!(counts(&db), before);
}

#[tokio::test]
async fn attachments_icons_and_history_files_arrive_each_in_its_own_write() {
    let (_dir, db, vault_db) = vault();
    let run = import(
        &vault_db,
        with_attachments(),
        &ExistingKeys::new(),
        OnDuplicate::Create,
        None,
        None,
    )
    .await;
    run.result.expect("import");
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_binaries"),
        2
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_snapshot_binaries WHERE file_name = 'old.txt'"
        ),
        1
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_binaries WHERE type = 'attachment'"
        ),
        3
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_binaries WHERE type = 'icon'"
        ),
        1
    );
    let first = text(
        &db,
        "SELECT id FROM haex_passwords_item_details WHERE title = ?1",
        "First",
    )
    .unwrap();
    let icon = text(
        &db,
        "SELECT icon FROM haex_passwords_item_details WHERE id = ?1",
        &first,
    )
    .unwrap();
    assert!(icon.starts_with("binary:"), "{icon}");
    // The current state is the newest snapshot and names the attachment.
    let newest = text(
        &db,
        "SELECT snapshot_data FROM haex_passwords_item_snapshots WHERE item_id = ?1 ORDER BY rowid DESC LIMIT 1",
        &first,
    )
    .unwrap();
    assert!(newest.contains("a.txt"), "{newest}");
    // One snapshot for an entry with one attachment, not one per step.
    assert_eq!(
        count(
            &db,
            &format!(
                "SELECT COUNT(*) FROM haex_passwords_item_snapshots WHERE item_id = '{first}'"
            )
        ),
        1
    );
}

#[tokio::test]
async fn equal_bytes_are_one_binary() {
    let (_dir, db, vault_db) = vault();
    let mut a = item("A");
    let mut b = item("B");
    for i in [&mut a, &mut b] {
        i.attachments = vec![ImportAttachment {
            file_name: "same.txt".into(),
            bytes: b"same".to_vec(),
        }];
    }
    import(
        &vault_db,
        model_of(vec![a, b]),
        &ExistingKeys::new(),
        OnDuplicate::Create,
        None,
        None,
    )
    .await
    .result
    .expect("import");
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_binaries"),
        1
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_binaries"),
        2
    );
}

#[tokio::test]
async fn a_problem_at_one_place_does_not_stop_the_import_and_is_reported_without_a_value() {
    let (_dir, db, vault_db) = vault();
    let mut broken = item("Has a problem");
    broken.group_ref = Some("g1".into());
    broken.problems = vec![
        Problem::too_large("huge.bin", 26 * 1024 * 1024),
        Problem::field(
            AttentionKind::PasskeyKeyUnreadable,
            "passkey example.invalid",
        ),
    ];
    let mut model = model_of(vec![broken, item("Fine")]);
    model.groups.push(ImportGroup {
        reference: "g1".into(),
        parent_ref: None,
        name: "Top".into(),
        description: None,
        icon: None,
        is_recycle_bin: false,
        previous_parent_ref: None,
        color: None,
        sort_order: None,
    });
    model
        .source_problems
        .push(Problem::new(AttentionKind::SourceSetting));
    let report = import(
        &vault_db,
        model,
        &ExistingKeys::new(),
        OnDuplicate::Create,
        None,
        None,
    )
    .await
    .result
    .expect("import");
    assert_eq!(report.imported, 2);
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        2
    );
    let row = report
        .needs_attention
        .iter()
        .find(|r| r.kind == AttentionKind::AttachmentTooLarge)
        .expect("row");
    assert_eq!(row.title, "Has a problem");
    assert_eq!(row.folder_path, "Top");
    assert_eq!(row.file_name.as_deref(), Some("huge.bin"));
    assert_eq!(row.size_mib, Some(26.0));
    assert!(report
        .needs_attention
        .iter()
        .any(|r| r.kind == AttentionKind::SourceSetting));
    assert!(!format!("{report:?}").contains(MARKER));
    assert!(!report::render_text(&report).contains(MARKER));
}

#[tokio::test]
async fn a_tag_above_the_limit_is_shortened_and_the_report_counts_what_arrived() {
    let (_dir, db, vault_db) = vault();
    let long = "t".repeat(80);
    let mut model = with_attachments();
    model.items[0].tags.push(long.clone());
    model.items[0].passkeys.push(passkey("count"));
    let report = import(
        &vault_db,
        model,
        &ExistingKeys::new(),
        OnDuplicate::Create,
        None,
        None,
    )
    .await
    .result
    .expect("import");
    assert_eq!(
        (report.folders, report.attachments, report.passkeys),
        (0, 3, 1)
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_tags WHERE LENGTH(name) = 64"
        ),
        1
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_item_key_values WHERE LENGTH(value) = 80"
        ),
        1
    );
}
