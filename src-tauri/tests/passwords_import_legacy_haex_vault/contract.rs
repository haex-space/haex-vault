//! Everything the import contract names is written.

use super::*;

// --- US1: through the service --------------------------------------------------------------------

#[tokio::test]
async fn the_import_writes_everything_the_contract_names() {
    let f = fixture();
    let dir = source_dir();
    let vault = build(dir.path());
    let preview = f
        .service
        .import_preview(&Caller::User, Paths, request(&vault.path, PASSWORD))
        .await
        .expect("preview");
    assert_eq!(
        (
            preview.entries,
            preview.tags,
            preview.presets,
            preview.passkeys
        ),
        (8, 2, 2, 2)
    );
    assert_eq!(preview.trashed_entries, 2);
    assert_eq!(preview.warnings[0], "legacy_haex_vault_close_first");
    assert_eq!(
        count(&f.db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        0
    );

    let report = run(&f, request(&vault.path, PASSWORD), OnDuplicate::Skip)
        .await
        .expect("import");
    assert_eq!((report.imported, report.trashed), (8, 2));
    assert_eq!(
        text(
            &f.db,
            "SELECT color FROM haex_passwords_item_details WHERE title = 'Full Entry'"
        ),
        Some("#00ff00".into())
    );
    let aliases = text(
        &f.db,
        "SELECT autofill_aliases FROM haex_passwords_item_details WHERE title = 'Full Entry'",
    )
    .expect("aliases");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&aliases).expect("json"),
        serde_json::json!({ "username": ["email", "login"] })
    );
    assert_eq!(
        text(
            &f.db,
            "SELECT icon FROM haex_passwords_item_details WHERE title = 'Full Entry'"
        ),
        Some(format!("binary:{}", sha256_hex(ICON)))
    );
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_groups \
             WHERE name = 'Work' AND color = '#ff0000' AND sort_order = 2"
        ),
        1
    );
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_tags WHERE name = 'Work' AND color = '#123456'"
        ),
        1
    );
    let bytes: Vec<u8> =
        f.db.with_connection(|c| {
            Ok(c.query_row(
                "SELECT b.data FROM haex_passwords_binaries b \
                 JOIN haex_passwords_item_binaries i ON i.binary_hash = b.hash \
                 WHERE i.file_name = 'file.txt'",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("attachment");
    assert_eq!(bytes, ATTACHMENT);
    assert_eq!(
        count(
            &f.db,
            &format!(
                "SELECT COUNT(*) FROM haex_passwords_passkeys \
                 WHERE item_id IS NULL AND public_key = '{}'",
                vault.passkey.public_b64
            )
        ),
        1
    );
    assert_eq!(
        count(&f.db, "SELECT COUNT(*) FROM haex_passwords_passkeys"),
        2
    );
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_generator_presets WHERE name = 'Strong' AND is_default = 1"
        ),
        1
    );
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_group_items gi \
             JOIN haex_passwords_item_details d ON d.id = gi.item_id \
             WHERE d.title = 'Trashed' AND gi.group_id = 'trash'"
        ),
        1
    );
    assert_eq!(
        count(
            &f.db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE name = 'Old' AND parent_id = 'trash'"
        ),
        1
    );
    let kinds: Vec<AttentionKind> = report.needs_attention.iter().map(|r| r.kind).collect();
    for kind in [
        AttentionKind::HistoryUnreadable,
        AttentionKind::GroupReparented,
        AttentionKind::TagMerged,
        AttentionKind::IconNotMapped,
        AttentionKind::AttachmentUnreadable,
        AttentionKind::TotpInvalid,
    ] {
        assert!(kinds.contains(&kind), "{kind:?} is in the report");
    }
    assert!(!render_text(&report).contains(MARKER));
}
