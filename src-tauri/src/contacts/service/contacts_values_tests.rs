//! Values of unknown kinds, values of other contacts, removing the last name and number and deleting contacts.

use super::*;

#[tokio::test]
async fn values_of_unknown_kinds_survive_and_stay_read_only() {
    let vault = test_vault();
    let contact = vault
        .service
        .create(&Caller::User, &[], anna())
        .await
        .expect("create");
    let id = contact.id.clone();
    vault
        .db
        .write(move |tx| {
            tx.execute(
                "INSERT INTO haex_contacts_values (id, contact_id, kind, label, value, position) \
                 VALUES ('future', ?1, 'future_kind', 'other', 'something new', 0)",
                params![id],
            )?;
            Ok(())
        })
        .await
        .expect("a value of a newer version");

    let patch = ContactPatch {
        nickname: Patch::Set("Anni".into()),
        ..ContactPatch::default()
    };
    let updated = vault
        .service
        .update(&Caller::User, &[], &contact.id, patch)
        .await
        .expect("update");
    let future = updated
        .values
        .iter()
        .find(|v| v.id == "future")
        .expect("still there");
    assert!(!future.known);
    assert_eq!(future.value, "something new");

    let change = ContactPatch {
        values: Some(ValuesPatch {
            upsert: vec![ValueUpsert {
                id: Some("future".into()),
                kind: "future_kind".into(),
                label: "other".into(),
                value: "changed".into(),
                position: None,
            }],
            remove: vec![],
        }),
        ..ContactPatch::default()
    };
    // The kind is unknown, so the value check already refuses it.
    assert!(vault
        .service
        .update(&Caller::User, &[], &contact.id, change)
        .await
        .is_err());
    let remove = ContactPatch {
        values: Some(ValuesPatch {
            upsert: vec![],
            remove: vec!["future".into()],
        }),
        ..ContactPatch::default()
    };
    assert!(matches!(
        vault
            .service
            .update(&Caller::User, &[], &contact.id, remove)
            .await,
        Err(HaexError::ContactsUnknownKindReadOnly)
    ));
}

#[tokio::test]
async fn a_value_of_another_contact_is_not_found() {
    let vault = test_vault();
    let anna = vault
        .service
        .create(&Caller::User, &[], anna())
        .await
        .expect("create");
    let ben = vault
        .service
        .create(&Caller::User, &[], person("Ben", "Krüger", vec![]))
        .await
        .expect("create");
    let patch = ContactPatch {
        values: Some(ValuesPatch {
            upsert: vec![],
            remove: vec![anna.values[0].id.clone()],
        }),
        ..ContactPatch::default()
    };
    assert!(matches!(
        vault
            .service
            .update(&Caller::User, &[], &ben.id, patch)
            .await,
        Err(HaexError::ContactsNotFound)
    ));
}

#[tokio::test]
async fn removing_the_last_name_and_number_is_refused_and_writes_nothing() {
    let vault = test_vault();
    let contact = vault
        .service
        .create(
            &Caller::User,
            &[],
            person("Anna", "", vec![value("custom", "custom:x", "1")]),
        )
        .await
        .expect("create");
    let patch = ContactPatch {
        given_name: Patch::Clear,
        family_name: Patch::Clear,
        ..ContactPatch::default()
    };
    assert!(vault
        .service
        .update(&Caller::User, &[], &contact.id, patch)
        .await
        .is_err());
    let still = vault
        .service
        .get(&Caller::User, &[], &contact.id)
        .await
        .expect("get");
    assert_eq!(still.head.given_name.as_deref(), Some("Anna"));
}

#[tokio::test]
async fn deleting_removes_the_contact_and_its_values() {
    let vault = test_vault();
    let contact = vault
        .service
        .create(&Caller::User, &[], anna())
        .await
        .expect("create");
    vault
        .service
        .delete(&Caller::User, &[], vec![contact.id.clone()])
        .await
        .expect("delete");
    assert!(matches!(
        vault.service.get(&Caller::User, &[], &contact.id).await,
        Err(HaexError::ContactsNotFound)
    ));
    let left = vault
        .db
        .read_blocking(|q| {
            q.query_row("SELECT COUNT(*) FROM haex_contacts_values", &[], |r| {
                r.get::<_, i64>(0)
            })
        })
        .expect("count");
    assert_eq!(left, Some(0));
}
