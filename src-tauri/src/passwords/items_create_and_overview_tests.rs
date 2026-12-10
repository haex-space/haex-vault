//! Creating entries and what the overview and details show.

use super::*;
use crate::sync::row_ids::row_id_sql;

#[test]
fn create_item_stores_all_fields_and_returns_an_id() {
    let (_dir, db) = open_test_vault();
    let id = create(&db, &full_input());
    let d = detail(&db, &id);
    assert_eq!(d.header.id, id);
    assert_eq!(d.header.title.as_deref(), Some("Mail"));
    assert_eq!(d.header.username.as_deref(), Some("alice"));
    assert_eq!(d.header.url.as_deref(), Some("https://example.invalid"));
    assert_eq!(d.header.icon.as_deref(), Some("lucide:mail"));
    assert_eq!(d.header.color.as_deref(), Some("#336699"));
    assert_eq!(d.header.expires_at.as_deref(), Some("2030-01-31"));
    assert_eq!(d.note.as_deref(), Some(&*format!("{MARKER}-note")));
    assert_eq!(
        d.autofill_aliases.as_deref(),
        Some("{\"username\":[\"login\"]}")
    );
    assert_eq!((d.otp_digits, d.otp_period), (Some(8), Some(60)));
    assert_eq!(d.otp_algorithm.as_deref(), Some("SHA256"));
    assert!(d.header.has_password && d.header.has_totp && d.has_otp_secret);
    assert_eq!(d.otp_state, OtpState::Valid);
    // "Work" and "work " are one tag.
    let mut tags: Vec<_> = d.header.tags.iter().map(|t| t.name.clone()).collect();
    tags.sort();
    assert_eq!(tags, vec!["Bank".to_string(), "Work".to_string()]);
    // The custom field with an empty key was dropped, the other stored.
    assert_eq!(d.key_values.len(), 1);
    assert_eq!(d.key_values[0].key.as_deref(), Some("PIN"));
    assert!(d.key_values[0].has_value);
    // Timestamps are RFC 3339 with milliseconds.
    for stamp in [&d.header.created_at, &d.header.updated_at] {
        let text = stamp.as_deref().expect("stamp");
        assert_eq!(text.len(), 24, "{text}");
        assert!(text.ends_with('Z'));
    }
}

#[test]
fn an_empty_or_missing_title_is_stored_as_it_is() {
    let (_dir, db) = open_test_vault();
    let none = create(&db, &ItemInput::default());
    let empty = create(
        &db,
        &ItemInput {
            title: Some(String::new()),
            username: Some("bob".to_string()),
            ..ItemInput::default()
        },
    );
    let overview = read(&db, |q| items::load_overview(q)).expect("overview");
    let title_of = |id: &str| {
        overview
            .headers
            .iter()
            .find(|h| h.id == id)
            .expect("listed")
            .title
            .clone()
    };
    assert_eq!(title_of(&none), None);
    assert_eq!(title_of(&empty), Some(String::new()));
}

#[test]
fn the_overview_carries_no_secret_note_or_value() {
    let (_dir, db) = open_test_vault();
    let id = create(&db, &full_input());
    write(&db, |tx| {
        tx.execute(
            "INSERT INTO haex_passwords_groups (id, name) VALUES ('g1', 'Folder')",
            &[],
        )?;
        tx.execute(
            "INSERT INTO haex_passwords_groups (id, name) VALUES ('gone', 'Soon deleted')",
            &[],
        )?;
        tx.execute(
            concat!(
                "INSERT INTO haex_passwords_group_items (id, item_id, group_id) VALUES (",
                row_id_sql!("haex_passwords_group_items", "?1"),
                ", ?1, 'gone')"
            ),
            params![id],
        )?;
        Ok(())
    })
    .expect("seed");
    // A sync applies a remote delete with foreign keys off: the link then names a folder that
    // is not there.
    db.with_connection(|conn| {
        conn.execute_batch("PRAGMA foreign_keys = OFF")?;
        conn.execute("DELETE FROM haex_passwords_groups WHERE id = 'gone'", [])?;
        conn.execute_batch("PRAGMA foreign_keys = ON")?;
        Ok(())
    })
    .expect("dangling link");
    let overview = read(&db, |q| items::load_overview(q)).expect("overview");
    let json = serde_json::to_string(&overview).expect("json");
    assert!(!json.contains(MARKER), "{json}");
    let header = &overview.headers[0];
    assert!(header.has_password && header.has_totp);
    assert_eq!(header.passkey_count, 0);
    assert_eq!(
        header.group_id, None,
        "an unknown group id counts as the root"
    );
    assert_eq!(overview.groups.len(), 1);
    let work = overview
        .tags
        .iter()
        .find(|t| t.name == "Work")
        .expect("tag");
    assert_eq!(work.item_count, 1);
}

#[test]
fn get_item_reports_flags_for_secrets_and_the_custom_values() {
    let (_dir, db) = open_test_vault();
    let id = create(&db, &full_input());
    let json = serde_json::to_string(&detail(&db, &id)).expect("json");
    for secret in ["-password", "JBSWY3DPEHPK3PXP"] {
        assert!(!json.contains(secret), "{secret} leaked: {json}");
    }
    // The note and the custom values are part of the detail (custom values show unmasked,
    // spec 034 FR-005 as amended); password and TOTP secret are flags only.
    assert!(json.contains("-pin"));
    assert!(json.contains("hasPassword"));
    assert!(read(&db, |q| items::get_item(q, "missing"))
        .expect("get")
        .is_none());
}
