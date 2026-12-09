//! Writing a Bitwarden import and storing invalid values as found.

use super::*;

#[tokio::test]
async fn the_bitwarden_fixture_arrives_with_times_trash_history_and_tags() {
    let (_dir, db, vault_db) = vault();
    let run = import(
        &vault_db,
        bitwarden(),
        &ExistingKeys::new(),
        OnDuplicate::Create,
        None,
        None,
    )
    .await;
    let report = run.result.expect("import");
    assert_eq!(report.imported, 9);
    assert_eq!(report.trashed, 1);
    assert_eq!(report.history_states, 2);
    assert_eq!(report.skipped_duplicates, 0);
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        9
    );
    // Times come from the source, not the import.
    assert_eq!(
        text(
            &db,
            "SELECT created_at FROM haex_passwords_item_details WHERE title = ?1",
            "Mail"
        )
        .as_deref(),
        Some("2024-01-05T08:30:00.000Z")
    );
    assert_eq!(
        text(
            &db,
            "SELECT updated_at FROM haex_passwords_item_details WHERE title = ?1",
            "Mail"
        )
        .as_deref(),
        Some("2024-03-02T10:00:00.000Z")
    );
    // The folders nest; the trash row exists and holds the deleted entry, which remembers its folder.
    let work = text(
        &db,
        "SELECT id FROM haex_passwords_groups WHERE name = ?1",
        "Work",
    )
    .expect("Work");
    let email = text(
        &db,
        "SELECT parent_id FROM haex_passwords_groups WHERE name = ?1",
        "Email",
    );
    assert_eq!(email.as_deref(), Some(work.as_str()));
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE id = 'trash'"
        ),
        1
    );
    let deleted = text(
        &db,
        "SELECT id FROM haex_passwords_item_details WHERE title = ?1",
        "Deleted login",
    )
    .unwrap();
    assert_eq!(
        text(
            &db,
            "SELECT group_id FROM haex_passwords_group_items WHERE item_id = ?1",
            &deleted
        )
        .as_deref(),
        Some("trash")
    );
    assert_eq!(
        text(
            &db,
            "SELECT trashed_from_group_id FROM haex_passwords_group_items WHERE item_id = ?1",
            &deleted
        )
        .as_deref(),
        Some(work.as_str())
    );
    // History: the two source states with their times plus the current state, oldest first.
    let mail = text(
        &db,
        "SELECT id FROM haex_passwords_item_details WHERE title = ?1",
        "Mail",
    )
    .unwrap();
    assert_eq!(
        count(
            &db,
            &format!("SELECT COUNT(*) FROM haex_passwords_item_snapshots WHERE item_id = '{mail}'")
        ),
        3
    );
    assert_eq!(
        text(
            &db,
            "SELECT MIN(modified_at) FROM haex_passwords_item_snapshots WHERE item_id = ?1",
            &mail
        )
        .as_deref(),
        Some("2023-06-01T09:00:00.000Z")
    );
    // Tags: favourite, collection and secure note arrived; the same tag is one row.
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_tags WHERE name = 'Favorit'"
        ),
        1
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_tags WHERE name = 'Sammlung: Team'"
        ),
        1
    );
    // Progress reached the end of every phase it went through.
    assert!(run.events.iter().any(|p| p.phase == Phase::Groups));
    let last = run.events.last().expect("events");
    assert_eq!(last.done, last.total);
}

#[tokio::test]
async fn an_invalid_totp_is_stored_as_found() {
    let (_dir, db, vault_db) = vault();
    let run = import(
        &vault_db,
        bitwarden(),
        &ExistingKeys::new(),
        OnDuplicate::Create,
        None,
        None,
    )
    .await;
    let report = run.result.expect("import");
    assert!(report
        .needs_attention
        .iter()
        .any(|r| r.kind == AttentionKind::TotpInvalid && r.title == "Broken TOTP"));
    let id = text(
        &db,
        "SELECT id FROM haex_passwords_item_details WHERE title = ?1",
        "Broken TOTP",
    )
    .unwrap();
    assert_eq!(
        text(
            &db,
            "SELECT otp_secret FROM haex_passwords_item_details WHERE id = ?1",
            &id
        )
        .as_deref(),
        Some("not a secret!")
    );
    let state = vault_db
        .read(move |q| crate::passwords::items::get_item(q, &id).map_err(Into::into))
        .await
        .expect("read")
        .expect("item");
    assert_eq!(state.otp_state, crate::passwords::model::OtpState::Invalid);
}
