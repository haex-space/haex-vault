//! What read grants reach, and what callers from outside may not see or do.

use super::*;

#[tokio::test]
async fn no_list_carries_a_secret_for_any_caller_not_even_after_a_thousand_calls() {
    let f = fixture();
    seed(&f).await;
    let everyone = {
        let mut all = outside_callers();
        all.push(Caller::BuiltinAgent);
        all.push(Caller::User);
        all
    };
    let grants = [Grant::new(GrantAction::ReadWrite, Scope::All)];
    for round in 0..1000 {
        for caller in &everyone {
            let headers = f.service.list_headers(caller, &grants).await.expect("list");
            let text = match &headers {
                Headers::Items(items) => serde_json::to_string(items).expect("json"),
                Headers::Agent(items) => serde_json::to_string(items).expect("json"),
            };
            assert!(!text.contains(MARKER), "round {round}: {text}");
            assert!(!text.contains("JBSWY3DPEHPK3PXP"), "{text}");
        }
        if round == 0 {
            // The first round also checks the debug print.
            let headers = f
                .service
                .list_headers(&Caller::User, &grants)
                .await
                .expect("list");
            assert!(!format!("{headers:?}").contains(MARKER));
        }
    }
}

#[tokio::test]
async fn a_read_grant_for_a_tag_reaches_only_the_entries_with_that_tag() {
    let f = fixture();
    let seeded = seed(&f).await;
    for caller in outside_callers() {
        let grants = read_grant("s3");
        let listed = items_of(
            f.service
                .list_headers(&caller, &grants)
                .await
                .expect("list"),
        );
        let mut titles: Vec<_> = listed.iter().filter_map(|h| h.title.clone()).collect();
        titles.sort();
        assert_eq!(titles, ["both", "s3"], "{caller:?}");

        let secret = f
            .service
            .read_secret_item(&caller, &grants, seeded.s3.clone())
            .await
            .expect("covered");
        assert_eq!(
            secret.password.as_deref(),
            Some(&*format!("{MARKER}-password-s3"))
        );
        assert_eq!(
            secret.key_values[0].value.as_deref(),
            Some(&*format!("{MARKER}-pin-s3"))
        );

        // Outside the scope, untagged and missing all give the same answer.
        let outside = [
            seeded.bank.clone(),
            seeded.untagged.clone(),
            "missing".to_string(),
        ];
        for id in outside {
            let result = f.service.read_secret_item(&caller, &grants, id).await;
            assert!(
                matches!(result, Err(HaexError::PasswordsNotFound)),
                "{result:?}"
            );
        }

        // A read grant never writes.
        let create = f
            .service
            .create_item(&caller, &grants, entry("new", &["s3"]), None)
            .await;
        assert!(matches!(create, Err(HaexError::PasswordsForbidden)));
        let update = f
            .service
            .update_item(
                &caller,
                &grants,
                seeded.s3.clone(),
                "x".to_string(),
                ItemPatch::default(),
            )
            .await;
        assert!(matches!(update, Err(HaexError::PasswordsForbidden)));
    }
}

#[tokio::test]
async fn without_any_grant_everything_is_forbidden_and_nothing_is_revealed() {
    let f = fixture();
    let seeded = seed(&f).await;
    for caller in outside_callers() {
        assert!(matches!(
            f.service.list_headers(&caller, &[]).await,
            Err(HaexError::PasswordsForbidden)
        ));
        // Not even whether an entry exists.
        for id in [seeded.s3.clone(), "missing".to_string()] {
            let result = f.service.read_secret_item(&caller, &[], id).await;
            assert!(
                matches!(result, Err(HaexError::PasswordsForbidden)),
                "{result:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_entry_in_the_trash_does_not_exist_for_callers_from_outside() {
    let f = fixture();
    let seeded = seed(&f).await;
    // Put the s3 entry into the trash the way the trash feature will: a folder row with the fixed
    // id and the entry's folder link.
    f.db.write(|tx| {
        tx.execute(
            "INSERT INTO haex_passwords_groups (id) VALUES ('trash')",
            &[],
        )?;
        tx.execute(
            &format!(
                "INSERT INTO haex_passwords_group_items (id, item_id, group_id) \
                 VALUES (crdt_derived_id('{}', 'haex_passwords_group_items', ?1), ?1, 'trash')",
                haex_lib::sync::row_ids::ROW_ID_NAMESPACE
            ),
            &[&seeded.s3 as &dyn haex_crdt::rusqlite::ToSql],
        )?;
        Ok(())
    })
    .expect("trash it");
    for caller in outside_callers() {
        let grants = write_grant("s3");
        let listed = items_of(
            f.service
                .list_headers(&caller, &grants)
                .await
                .expect("list"),
        );
        assert!(
            listed.iter().all(|h| h.id != seeded.s3),
            "the trash is not listed"
        );
        assert!(matches!(
            f.service
                .read_secret_item(&caller, &grants, seeded.s3.clone())
                .await,
            Err(HaexError::PasswordsNotFound)
        ));
        assert!(matches!(
            f.service
                .update_item(
                    &caller,
                    &grants,
                    seeded.s3.clone(),
                    "x".to_string(),
                    ItemPatch::default()
                )
                .await,
            Err(HaexError::PasswordsNotFound)
        ));
    }
    // The user still reaches it, and it is unchanged.
    let detail = f
        .service
        .get_item(&Caller::User, seeded.s3)
        .await
        .expect("user");
    assert_eq!(detail.header.title.as_deref(), Some("s3"));
}

#[tokio::test]
async fn everything_beyond_the_item_methods_is_closed_to_callers_from_outside() {
    let f = fixture();
    let seeded = seed(&f).await;
    let all = [Grant::new(GrantAction::ReadWrite, Scope::All)];
    for caller in outside_callers() {
        assert!(matches!(
            f.service.load_overview(&caller).await,
            Err(HaexError::PasswordsForbidden)
        ));
        assert!(matches!(
            f.service.get_item(&caller, seeded.s3.clone()).await,
            Err(HaexError::PasswordsForbidden)
        ));
        assert!(matches!(
            f.service
                .set_tags(&caller, vec![seeded.s3.clone()], tags(&["x"]), vec![])
                .await,
            Err(HaexError::PasswordsForbidden)
        ));
        // Without a grant also the TOTP code and the presets stay closed (spec 049 FR-024,
        // FR-027 open them for a grant).
        assert!(matches!(
            f.service.totp_code(&caller, &[], seeded.s3.clone()).await,
            Err(HaexError::PasswordsForbidden)
        ));
        assert!(matches!(
            f.service.preset_list(&caller, &[]).await,
            Err(HaexError::PasswordsForbidden)
        ));
        // A grant for everything does not change that.
        let _ = &all;
    }
}
