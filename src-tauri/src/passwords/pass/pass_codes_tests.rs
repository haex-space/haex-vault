//! Validating, storing and replacing the codes of a pass.

use super::*;

#[tokio::test]
async fn a_code_typed_by_hand_must_fit_its_format() {
    let (_dir, db, service) = setup();
    let refused = service
        .pass_create(
            &Caller::User,
            PassInput {
                codes: vec![code("ean13", "4006381333932", 3)],
                ..PassInput::default()
            },
            None,
        )
        .await;
    match refused {
        Err(HaexError::PassRefused {
            code,
            position,
            reason,
        }) => {
            assert_eq!(code, "code_invalid");
            assert_eq!(position, Some(3));
            assert_eq!(reason.as_deref(), Some("bad_check_digit"));
        }
        other => panic!("{other:?}"),
    }
    let unknown = service
        .pass_create(
            &Caller::User,
            PassInput {
                codes: vec![code("code39", "ABC", 0)],
                ..PassInput::default()
            },
            None,
        )
        .await;
    assert!(
        matches!(&unknown, Err(HaexError::PassRefused { reason, .. }) if reason.as_deref() == Some("unknown_format")),
        "{unknown:?}"
    );
    // Nothing was left behind by the refused creations.
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        0
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_pass_barcodes"),
        0
    );
}

#[tokio::test]
async fn the_error_of_a_refused_code_never_holds_its_value() {
    let (_dir, _db, service) = setup();
    let refused = service
        .pass_create(
            &Caller::User,
            PassInput {
                codes: vec![code("ean13", MARKER, 0)],
                ..PassInput::default()
            },
            None,
        )
        .await
        .expect_err("refused");
    assert!(!format!("{refused:?} {refused}").contains(MARKER));
}

#[tokio::test]
async fn codes_are_replaced_by_id_so_a_kept_code_keeps_its_row() {
    let (_dir, db, service) = setup();
    let pass = service
        .pass_create(&Caller::User, concert(), None)
        .await
        .expect("pass");
    let id = pass.header.id.clone();
    let before = service
        .pass_codes(&Caller::User, id.clone())
        .await
        .expect("codes");
    let (first, second) = (before[0].clone(), before[1].clone());

    let patch = PassPatch {
        codes: Some(vec![
            // The first code keeps its row and gets a label; the second is gone; one is new.
            CodeInput {
                label: Some("Entry".to_owned()),
                ..as_input(&first)
            },
            code("aztec", "AZTEC-1", 1),
        ]),
        ..PassPatch::default()
    };
    service
        .pass_update(&Caller::User, id.clone(), token(&pass), patch)
        .await
        .expect("update");

    let after = service
        .pass_codes(&Caller::User, id.clone())
        .await
        .expect("codes");
    assert_eq!(after.len(), 2);
    assert_eq!(after[0].id, first.id, "the kept code keeps its row");
    assert_eq!(after[0].label.as_deref(), Some("Entry"));
    assert_eq!(after[1].format, "aztec");
    assert!(
        after.iter().all(|c| c.id != second.id),
        "the dropped code is gone"
    );
    assert_eq!(stands(&db, &id), 2, "the edit is one more state");
}

#[tokio::test]
async fn a_flagged_code_stays_as_it_is_until_it_is_edited() {
    let (_dir, db, service) = setup();
    let pass = service
        .pass_create(&Caller::User, concert(), None)
        .await
        .expect("pass");
    let id = pass.header.id.clone();
    // Make the second code arrive the way sync delivers a code that does not fit.
    let stored = service
        .pass_codes(&Caller::User, id.clone())
        .await
        .expect("codes");
    db.with_connection(|c| {
        c.execute(
            "UPDATE haex_passwords_pass_barcodes SET format = 'ean13', value = '123', \
             flag = 'invalid_value' WHERE id = ?1",
            [&stored[1].id],
        )?;
        Ok(())
    })
    .expect("flag it");
    let bad = service
        .pass_codes(&Caller::User, id.clone())
        .await
        .expect("codes")[1]
        .clone();
    assert_eq!(bad.flag.as_deref(), Some("invalid_value"));

    // Saving the list with the code unchanged is not refused and keeps the flag.
    let current = service
        .get_item(&Caller::User, id.clone())
        .await
        .expect("get");
    service
        .pass_update(
            &Caller::User,
            id.clone(),
            token(&current),
            PassPatch {
                codes: Some(vec![
                    as_input(&stored[0]),
                    CodeInput {
                        label: Some("kept".to_owned()),
                        ..as_input(&bad)
                    },
                ]),
                ..PassPatch::default()
            },
        )
        .await
        .expect("an unchanged flagged code is kept");
    let kept = service
        .pass_codes(&Caller::User, id.clone())
        .await
        .expect("codes")[1]
        .clone();
    assert_eq!(kept.flag.as_deref(), Some("invalid_value"));
    assert_eq!(kept.label.as_deref(), Some("kept"));

    // Repairing it checks the new value and clears the flag.
    let current = service
        .get_item(&Caller::User, id.clone())
        .await
        .expect("get");
    service
        .pass_update(
            &Caller::User,
            id.clone(),
            token(&current),
            PassPatch {
                codes: Some(vec![
                    as_input(&stored[0]),
                    CodeInput {
                        value: "4006381333931".to_owned(),
                        ..as_input(&bad)
                    },
                ]),
                ..PassPatch::default()
            },
        )
        .await
        .expect("repair");
    let repaired = service.pass_codes(&Caller::User, id).await.expect("codes")[1].clone();
    assert_eq!(repaired.flag, None);
    assert_eq!(repaired.value, "4006381333931");
}
