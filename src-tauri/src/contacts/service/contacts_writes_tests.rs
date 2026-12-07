//! Creating contacts, refusing invalid input, partial updates and head fields.

use super::*;

#[tokio::test]
async fn a_new_contact_keeps_its_values_and_origin() {
    let vault = test_vault();
    let contact = vault
        .service
        .create(&Caller::User, &[], anna())
        .await
        .expect("create");
    assert_eq!(contact.name, "Anna Beck");
    assert_eq!(contact.values.len(), 4);
    assert!(contact.values.iter().all(|v| v.known));
    assert_eq!(contact.origin.kind, OriginKind::Haex);
    assert_eq!(contact.origin.caller, "user");
    assert_eq!(contact.origin.device, vault.db.device_id().to_string());

    let again = vault
        .service
        .get(&Caller::User, &[], &contact.id)
        .await
        .expect("get");
    assert_eq!(again, contact);
    let headers: Vec<_> = vault
        .service
        .list(&Caller::User, &[])
        .await
        .expect("list")
        .into_iter()
        .filter(|header| !header.is_self)
        .collect();
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].phones, ["0170 1234567", "030 5550101"]);
    assert_eq!(headers[0].emails, ["anna@example.org"]);
}

#[tokio::test]
async fn a_contact_without_anything_to_find_it_by_is_refused() {
    let vault = test_vault();
    let mut empty = person(" ", "", vec![value("custom", "custom:Notiz", "x")]);
    empty.head.given_name = None;
    let refused = vault.service.create(&Caller::User, &[], empty).await;
    assert!(matches!(refused, Err(HaexError::ContactsInvalid { .. })));
}

#[tokio::test]
async fn invalid_values_and_long_notes_are_refused() {
    let vault = test_vault();
    let bad = person("A", "B", vec![value("email", "home", "no-at-sign")]);
    assert!(matches!(
        vault.service.create(&Caller::User, &[], bad).await,
        Err(HaexError::ContactsInvalid { .. })
    ));
    let mut long = person("A", "B", vec![]);
    long.head.note = Some("x".repeat(64 * 1024 + 1));
    assert!(matches!(
        vault.service.create(&Caller::User, &[], long).await,
        Err(HaexError::ContactsInvalid { .. })
    ));
}

#[tokio::test]
async fn an_update_touches_only_the_rows_it_names() {
    let vault = test_vault();
    let contact = vault
        .service
        .create(&Caller::User, &[], anna())
        .await
        .expect("create");
    let mobile = contact
        .values
        .iter()
        .find(|v| v.label == "mobile")
        .expect("mobile")
        .clone();
    let home = contact
        .values
        .iter()
        .find(|v| v.label == "home" && v.kind == "phone")
        .expect("home")
        .clone();
    let home_before = value_hlc(&vault, &home.id);

    let patch = ContactPatch {
        values: Some(ValuesPatch {
            upsert: vec![ValueUpsert {
                id: Some(mobile.id.clone()),
                kind: "phone".into(),
                label: "mobile".into(),
                value: "0171 7654321".into(),
                position: None,
            }],
            remove: vec![],
        }),
        ..ContactPatch::default()
    };
    let updated = vault
        .service
        .update(&Caller::User, &[], &contact.id, patch)
        .await
        .expect("update");
    let changed = updated
        .values
        .iter()
        .find(|v| v.id == mobile.id)
        .expect("same row");
    assert_eq!(changed.value, "0171 7654321");
    assert_eq!(value_hlc(&vault, &home.id), home_before, "untouched row");
    assert_eq!(updated.values.len(), 4);
}

#[tokio::test]
async fn head_fields_are_set_cleared_or_kept() {
    let vault = test_vault();
    let mut input = anna();
    input.head.organization = Some("Gärtnerei".into());
    let contact = vault
        .service
        .create(&Caller::User, &[], input)
        .await
        .expect("create");
    let patch = ContactPatch {
        nickname: Patch::Set("Anni".into()),
        organization: Patch::Clear,
        ..ContactPatch::default()
    };
    let updated = vault
        .service
        .update(&Caller::User, &[], &contact.id, patch)
        .await
        .expect("update");
    assert_eq!(updated.head.nickname.as_deref(), Some("Anni"));
    assert_eq!(updated.head.organization, None);
    assert_eq!(updated.head.given_name.as_deref(), Some("Anna"));
}
