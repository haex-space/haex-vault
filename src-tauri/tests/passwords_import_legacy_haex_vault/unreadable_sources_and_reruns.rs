//! Unreadable sources, untouched source files, cancellation and repeated runs.

use super::*;

// --- US2: failures, the untouched source, the WAL, the cancel ------------------------------------

#[tokio::test]
async fn every_unreadable_file_explains_itself_and_writes_nothing() {
    let f = fixture();
    let before = counts(&f.db);
    let dir = source_dir();
    let vault = build(dir.path());
    assert_eq!(
        reason(run(&f, request(&vault.path, "wrong"), OnDuplicate::Skip).await),
        "legacy_haex_vault_locked"
    );

    let other = source_dir();
    let random: Vec<u8> = (0..8192u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8)
        .collect();
    let random_path = other.path().join("random.db");
    std::fs::write(&random_path, random).expect("write");
    assert_eq!(
        reason(run(&f, request(&random_path, PASSWORD), OnDuplicate::Skip).await),
        "legacy_haex_vault_locked"
    );
    let empty_path = other.path().join("empty.db");
    std::fs::write(&empty_path, b"").expect("write");
    assert_eq!(
        reason(run(&f, request(&empty_path, PASSWORD), OnDuplicate::Skip).await),
        "unsupported_format"
    );
    let plain_path = other.path().join("plain.db");
    let plain = haex_crdt::rusqlite::Connection::open(&plain_path).expect("plain");
    plain
        .execute_batch("CREATE TABLE t (x); INSERT INTO t VALUES (zeroblob(8192));")
        .expect("fill");
    drop(plain);
    assert_eq!(
        reason(run(&f, request(&plain_path, PASSWORD), OnDuplicate::Skip).await),
        "unsupported_format"
    );

    let no_passwords = source_dir();
    let path = no_passwords.path().join("vault.db");
    let conn = open(&path);
    conn.execute_batch(
        "CREATE TABLE haex_settings (id TEXT PRIMARY KEY, v BLOB); \
                        INSERT INTO haex_settings VALUES ('a', zeroblob(8192));",
    )
    .expect("settings");
    drop(conn);
    assert_eq!(
        reason(run(&f, request(&path, PASSWORD), OnDuplicate::Skip).await),
        "no_passwords"
    );

    let missing_column = source_dir();
    let path = missing_column.path().join("vault.db");
    let conn = open(&path);
    create_schema(&conn);
    conn.execute_batch("ALTER TABLE haex_passwords_item_details DROP COLUMN password")
        .expect("drop column");
    drop(conn);
    assert_eq!(
        reason(run(&f, request(&path, PASSWORD), OnDuplicate::Skip).await),
        "unsupported_format"
    );
    assert_eq!(counts(&f.db), before);
}

#[tokio::test]
async fn an_unknown_column_is_reported_and_the_import_goes_on() {
    let f = fixture();
    let dir = source_dir();
    let vault = build(dir.path());
    let conn = open(&vault.path);
    conn.execute_batch("ALTER TABLE haex_passwords_item_details ADD COLUMN foo TEXT")
        .expect("column");
    drop(conn);
    let report = run(&f, request(&vault.path, PASSWORD), OnDuplicate::Skip)
        .await
        .expect("import");
    assert!(report
        .needs_attention
        .iter()
        .any(|r| r.kind == AttentionKind::UnknownSourceData
            && r.field.as_deref() == Some("haex_passwords_item_details.foo")));
}

#[tokio::test]
async fn the_source_and_its_wal_stay_untouched_and_the_wal_arrives() {
    let f = fixture();
    let dir = source_dir();
    let (vault, writer) = build_with_wal(dir.path());
    let before = sha256_files(&vault.path);
    assert!(
        before.contains_key("vault.db-wal"),
        "the fixture keeps a -wal"
    );

    f.service
        .import_preview(&Caller::User, Paths, request(&vault.path, PASSWORD))
        .await
        .expect("preview");
    reason(run(&f, request(&vault.path, "wrong"), OnDuplicate::Skip).await);
    let cancel = AtomicBool::new(true);
    let _ = f
        .service
        .import_run(
            &Caller::User,
            Paths,
            request(&vault.path, PASSWORD),
            OnDuplicate::Skip,
            &cancel,
            &|_| {},
        )
        .await;
    let report = run(&f, request(&vault.path, PASSWORD), OnDuplicate::Skip)
        .await
        .expect("import");
    assert_eq!(
        report.imported, 9,
        "the eight entries and the one only in the -wal"
    );
    assert_eq!(
        count(
            &f.db,
            &format!(
                "SELECT COUNT(*) FROM haex_passwords_item_details WHERE title = '{WAL_TITLE}'"
            )
        ),
        1
    );
    assert_eq!(
        sha256_files(&vault.path),
        before,
        "no byte and no file changed"
    );
    drop(writer);
}

#[cfg(unix)]
#[tokio::test]
async fn a_read_only_place_is_enough() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    let dir = source_dir();
    let vault = build(dir.path());
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).expect("chmod");
    let result = run(&f, request(&vault.path, PASSWORD), OnDuplicate::Skip).await;
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).expect("chmod");
    assert_eq!(result.expect("import").imported, 8);
}

#[tokio::test]
async fn a_cancel_after_the_extras_leaves_nothing() {
    let f = fixture();
    let before = counts(&f.db);
    let dir = source_dir();
    let vault = build(dir.path());
    let cancel = AtomicBool::new(false);
    let progress = |p: Progress| {
        if p.phase == Phase::Attachments {
            cancel.store(true, Ordering::SeqCst);
        }
    };
    let result = f
        .service
        .import_run(
            &Caller::User,
            Paths,
            request(&vault.path, PASSWORD),
            OnDuplicate::Create,
            &cancel,
            &progress,
        )
        .await;
    assert_eq!(reason(result), "cancelled");
    assert_eq!(
        counts(&f.db),
        before,
        "no entry, folder, tag, passkey or preset is left"
    );
}

// --- US3: a second run ---------------------------------------------------------------------------

#[tokio::test]
async fn a_second_run_adds_no_folder_tag_passkey_or_preset() {
    let f = fixture();
    let dir = source_dir();
    let vault = build(dir.path());
    run(&f, request(&vault.path, PASSWORD), OnDuplicate::Skip)
        .await
        .expect("first");
    let before = counts(&f.db);
    let preview = f
        .service
        .import_preview(&Caller::User, Paths, request(&vault.path, PASSWORD))
        .await
        .expect("preview");
    assert_eq!(
        preview.duplicates, 6,
        "every entry outside the trash is there"
    );
    let again = run(&f, request(&vault.path, PASSWORD), OnDuplicate::Skip)
        .await
        .expect("again");
    assert_eq!(again.skipped_duplicates, 6);
    assert_eq!(
        again.imported, 2,
        "entries in the trash are no duplicates (spec 034), so the two trashed ones come again"
    );
    let after = counts(&f.db);
    for table in [
        "haex_passwords_groups",
        "haex_passwords_tags",
        "haex_passwords_passkeys",
        "haex_passwords_generator_presets",
        "haex_passwords_binaries",
    ] {
        assert_eq!(after[table], before[table], "{table}");
    }
    assert!(again
        .needs_attention
        .iter()
        .any(|r| r.kind == AttentionKind::PasskeyDuplicate));
}
