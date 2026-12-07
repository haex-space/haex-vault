//! What an imported entry carries: fields, history, passkeys, folders, trash, icons, tags and presets.

use super::*;

#[test]
fn the_full_entry_arrives_with_every_field() {
    let dir = source_dir();
    let vault = build(dir.path());
    let model = read_model(&vault.path);
    assert_eq!(model.items.len(), 8);
    let full = &model.items[0];
    assert_eq!(full.title.as_deref(), Some("Full Entry"));
    assert_eq!(full.username.as_deref(), Some("alice"));
    assert_eq!(
        full.password.as_deref(),
        Some(format!("{MARKER}-full").as_str())
    );
    assert_eq!(full.note.as_deref(), Some("a note"));
    assert_eq!(full.url.as_deref(), Some("https://example.invalid"));
    assert_eq!(full.color.as_deref(), Some("#00ff00"));
    assert_eq!(full.otp_raw.as_deref(), Some("JBSWY3DPEHPK3PXP"));
    assert_eq!(
        (
            full.otp_digits,
            full.otp_period,
            full.otp_algorithm.as_deref()
        ),
        (Some(8), Some(60), Some("SHA256"))
    );
    assert_eq!(full.expires_at.as_deref(), Some("2027-01-31"));
    assert_eq!(
        full.autofill_aliases,
        Some(serde_json::json!({ "username": ["email", "login"] }))
    );
    assert_eq!(full.created_at.as_deref(), Some("2024-01-02T03:04:05.000Z"));
    assert_eq!(full.updated_at.as_deref(), Some("2024-02-03T04:05:06.789Z"));
    assert_eq!(full.icon, Some(IconRef::Custom(ICON.to_vec())));
    assert_eq!(full.group_ref.as_deref(), Some("g-deep"));
    assert!(!full.trashed);
    let keys: Vec<&str> = full.key_values.iter().map(|kv| kv.key.as_str()).collect();
    assert_eq!(
        keys,
        ["first", "second", "third"],
        "the order of the editor (rowid)"
    );
    assert_eq!(full.tags, ["Work", "Private"]);
    assert_eq!(full.attachments.len(), 1);
    assert_eq!(full.attachments[0].file_name, "file.txt");
    assert_eq!(full.attachments[0].bytes, ATTACHMENT);
    let kinds: Vec<AttentionKind> = full.problems.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [AttentionKind::HistoryUnreadable],
        "only the broken state"
    );
}

#[test]
fn the_history_of_all_three_shapes_arrives_in_order_and_a_broken_state_is_reported() {
    let dir = source_dir();
    let vault = build(dir.path());
    let full = read_model(&vault.path).items.remove(0);
    let titles: Vec<&str> = full
        .history
        .iter()
        .map(|s| s.data.title.as_deref().unwrap_or_default())
        .collect();
    assert_eq!(titles, ["Full v1", "Full v2", "Full v3"]);
    assert_eq!(
        full.history[0].modified_at.as_deref(),
        Some("2023-01-01T00:00:00.000Z")
    );
    assert_eq!(full.history[0].data.icon.as_deref(), Some("lucide:key"));
    assert_eq!(full.history[0].data.tag_names, ["Work"]);
    assert_eq!(
        full.history[1].attachments.len(),
        1,
        "from snapshot_binaries"
    );
    assert_eq!(full.history[1].attachments[0].bytes, HISTORY_ATTACHMENT);
    assert_eq!(
        full.problems
            .iter()
            .filter(|p| p.kind == AttentionKind::HistoryUnreadable)
            .count(),
        1
    );
}

#[test]
fn the_passkeys_arrive_one_to_one_with_their_public_key() {
    let dir = source_dir();
    let vault = build(dir.path());
    let model = read_model(&vault.path);
    let on_entry = &model.items[0].passkeys;
    assert_eq!(on_entry.len(), 1);
    let pk = &on_entry[0];
    assert_eq!(pk.public_key, vault.passkey.public_b64);
    assert_eq!(pk.private_key.as_str(), vault.passkey.private_b64);
    assert_eq!(pk.credential_id, "Y3JlZC1mdWxs");
    assert_eq!(pk.nickname.as_deref(), Some("Laptop"));
    assert_eq!((pk.sign_count, pk.is_discoverable), (5, true));
    assert_eq!(pk.created_at.as_deref(), Some("2024-05-01T10:00:00.000Z"));
    assert_eq!(pk.last_used_at.as_deref(), Some("2024-06-01T10:00:00.000Z"));
    assert_eq!(model.passkeys.len(), 1, "the passkey of no entry");
    assert_eq!(model.passkeys[0].item_id, None);
    assert!(!model.passkeys[0].is_discoverable);
}

#[test]
fn folders_come_parents_first_and_broken_parents_go_to_the_top() {
    let dir = source_dir();
    let vault = build(dir.path());
    let model = read_model(&vault.path);
    let position = |r: &str| {
        model
            .groups
            .iter()
            .position(|g| g.reference == r)
            .unwrap_or_else(|| panic!("{r}"))
    };
    assert!(position("g-work") < position("g-mail"));
    assert!(position("g-mail") < position("g-deep"));
    assert!(position("trash") < position("g-old"));
    let work = &model.groups[position("g-work")];
    assert_eq!(
        (
            work.color.as_deref(),
            work.sort_order,
            work.description.as_deref()
        ),
        (Some("#ff0000"), Some(2), Some("Work stuff"))
    );
    assert_eq!(
        work.icon,
        Some(IconRef::Standard("lucide:briefcase".into()))
    );
    assert!(model.groups[position("trash")].is_recycle_bin);
    assert_eq!(model.groups[position("g-orphan")].parent_ref, None);
    assert_eq!(model.groups[position("g-cycle-a")].parent_ref, None);
    assert_eq!(
        model.groups[position("g-cycle-b")].parent_ref.as_deref(),
        Some("g-cycle-a")
    );
    assert_eq!(
        model
            .source_problems
            .iter()
            .filter(|p| p.kind == AttentionKind::GroupReparented)
            .count(),
        2
    );
}

#[test]
fn trash_icons_tags_and_presets_follow_the_contract() {
    let dir = source_dir();
    let vault = build(dir.path());
    let model = read_model(&vault.path);
    let by_title = |t: &str| {
        model
            .items
            .iter()
            .find(|i| i.title.as_deref() == Some(t))
            .unwrap_or_else(|| panic!("{t}"))
    };
    assert!(by_title("Trashed").trashed);
    assert!(
        by_title("In an old folder").trashed,
        "below a folder in the trash"
    );
    let null_otp = by_title("Null OTP");
    assert_eq!(
        null_otp.icon,
        Some(IconRef::Standard("lucide:landmark".into()))
    );
    assert_eq!(null_otp.otp_digits, None);
    assert!(null_otp
        .problems
        .iter()
        .any(|p| p.kind == AttentionKind::TotpInvalid));
    assert_eq!(
        by_title("Lucide icon").icon,
        Some(IconRef::Standard("lucide:key".into()))
    );
    for title in ["Unknown icon", "Missing picture"] {
        let item = by_title(title);
        assert_eq!(item.icon, None, "{title}");
        assert!(item
            .problems
            .iter()
            .any(|p| p.kind == AttentionKind::IconNotMapped));
    }
    let broken = by_title("Broken attachment");
    assert!(broken.attachments.is_empty());
    assert!(broken
        .problems
        .iter()
        .any(|p| p.kind == AttentionKind::AttachmentUnreadable
            && p.file_name.as_deref() == Some("broken.bin")));
    assert_eq!(
        model.tag_colors,
        [("Work".to_string(), "#123456".to_string())]
    );
    assert!(model
        .source_problems
        .iter()
        .any(|p| p.kind == AttentionKind::TagMerged));
    let presets: Vec<(&str, bool)> = model
        .presets
        .iter()
        .map(|p| (p.name.as_str(), p.is_default))
        .collect();
    assert_eq!(presets, [("Strong", true), ("PIN", false)]);
    assert_eq!(model.presets[1].length, 6);
}
