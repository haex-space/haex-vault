//! KeePass imports: counts, reports, secrets, failures and cancellation.

use super::*;

#[tokio::test]
async fn the_keepass_counts_match_the_source_down_to_the_trash() {
    let f = fixture();
    let request = keepass_request(&f, PASSWORD);
    let preview = f
        .service
        .import_preview(&Caller::User, Paths, request)
        .await
        .expect("preview");
    assert_eq!(
        count(&f.db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        0,
        "a preview writes nothing"
    );
    let report = run(&f, keepass_request(&f, PASSWORD), OnDuplicate::Create)
        .await
        .expect("import");
    // The source holds 12 entries (root 1, work 8, servers 1, bin 1+1); all of them arrive.
    assert_eq!(preview.entries, 12);
    assert_eq!(report.imported, preview.entries);
    assert_eq!(
        count(&f.db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        12
    );
    assert_eq!(report.trashed, 2);
    assert_eq!(report.skipped_duplicates, 0);
    // Folders: Work, Servers, Old (the bin is the trash row).
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE id <> 'trash'"
        ),
        3
    );
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE id = 'trash'"
        ),
        1
    );
    // Both trashed entries are in the trash, one directly, one below the sub-folder.
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_group_items WHERE group_id = 'trash'"
        ),
        1
    );
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE parent_id = 'trash'"
        ),
        1
    );
    // The history of three states and its attachment arrived beside the current state.
    let history_item: String =
        f.db.with_connection(|c| {
            Ok(c.query_row(
                "SELECT id FROM haex_passwords_item_details WHERE title = 'History v3'",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("history item");
    assert_eq!(
        count(&f.db, &format!("SELECT COUNT(*) FROM haex_passwords_item_snapshots WHERE item_id = '{history_item}'")),
        4
    );
}

#[tokio::test]
async fn nothing_is_lost_without_a_line_in_the_report() {
    let f = fixture();
    let report = run(&f, keepass_request(&f, PASSWORD), OnDuplicate::Create)
        .await
        .expect("import");
    let kinds: Vec<AttentionKind> = report.needs_attention.iter().map(|r| r.kind).collect();
    // The 26 MiB attachment, the broken TOTP, the unknown icon, the unreadable passkey key and the
    // application settings each have a row.
    for expected in [
        AttentionKind::AttachmentTooLarge,
        AttentionKind::TotpInvalid,
        AttentionKind::IconNotMapped,
        AttentionKind::PasskeyKeyUnreadable,
        AttentionKind::SourceSetting,
    ] {
        assert!(kinds.contains(&expected), "{expected:?} in {kinds:?}");
    }
    let large = report
        .needs_attention
        .iter()
        .find(|r| r.kind == AttentionKind::AttachmentTooLarge)
        .expect("row");
    assert_eq!(large.title, "Mail");
    assert_eq!(large.folder_path, "Work");
    assert_eq!(large.file_name.as_deref(), Some("huge.bin"));
    // The attachment that fits arrived; the passkeys of the three algorithms arrived with a public key.
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_item_binaries WHERE file_name = 'readme.txt'"
        ),
        1
    );
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_item_binaries WHERE file_name = 'huge.bin'"
        ),
        0
    );
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_passkeys WHERE public_key <> ''"
        ),
        3
    );
    // The note with a line break survived.
    let note: String =
        f.db.with_connection(|c| {
            Ok(c.query_row(
                "SELECT note FROM haex_passwords_item_details WHERE title = 'Mail'",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("note");
    assert_eq!(note, "line one\nline two");
}

#[tokio::test]
async fn the_report_text_and_every_error_carry_no_planted_secret() {
    let f = fixture();
    let report = run(&f, keepass_request(&f, PASSWORD), OnDuplicate::Create)
        .await
        .expect("import");
    assert!(!format!("{report:?}").contains(MARKER));
    let text = render_text(&report);
    assert!(!text.contains(MARKER));
    assert!(text.contains("attachment_too_large") && text.contains("huge.bin"));
    let error = run(
        &f,
        keepass_request(&f, "wrong-password-plant"),
        OnDuplicate::Create,
    )
    .await
    .expect_err("wrong");
    assert!(!format!("{error:?} {error}").contains("wrong-password-plant"));
}

#[tokio::test]
async fn wrong_credentials_and_a_corrupt_file_change_nothing() {
    let f = fixture();
    let before = counts(&f.db);
    match run(&f, keepass_request(&f, "nope"), OnDuplicate::Create).await {
        Err(HaexError::PasswordsImportFailed { reason }) => {
            assert_eq!(reason, "wrong_credentials")
        }
        other => panic!("{other:?}"),
    }
    let broken = f.dir.path().join("broken.kdbx");
    std::fs::write(&broken, b"not a database at all").expect("write");
    let request = ImportRequest {
        source: ImportSource::Keepass,
        file: chosen(&broken),
        password: Some(Zeroizing::new(PASSWORD.to_string())),
        key_file: None,
    };
    match run(&f, request, OnDuplicate::Create).await {
        Err(HaexError::PasswordsImportFailed { reason }) => assert_eq!(reason, "corrupt"),
        other => panic!("{other:?}"),
    }
    let missing = ImportRequest {
        source: ImportSource::Bitwarden,
        file: chosen(&f.dir.path().join("nothing.json")),
        password: None,
        key_file: None,
    };
    match run(&f, missing, OnDuplicate::Create).await {
        Err(HaexError::PasswordsImportFailed { reason }) => assert_eq!(reason, "unreadable"),
        other => panic!("{other:?}"),
    }
    assert_eq!(counts(&f.db), before);
}

#[tokio::test]
async fn a_cancelled_run_leaves_nothing() {
    let f = fixture();
    let before = counts(&f.db);
    let cancel = AtomicBool::new(false);
    let progress = |p: Progress| {
        if p.phase == Phase::Items && p.done >= 3 {
            cancel.store(true, Ordering::SeqCst);
        }
    };
    let result = f
        .service
        .import_run(
            &Caller::User,
            Paths,
            keepass_request(&f, PASSWORD),
            OnDuplicate::Create,
            &cancel,
            &progress,
        )
        .await;
    match result {
        Err(HaexError::PasswordsImportFailed { reason }) => assert_eq!(reason, "cancelled"),
        other => panic!("{other:?}"),
    }
    assert_eq!(counts(&f.db), before);
}
