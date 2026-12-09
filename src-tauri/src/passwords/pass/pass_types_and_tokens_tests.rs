//! Stale tokens, the fixed type of an entry and unknown kinds.

use super::*;

#[tokio::test]
async fn an_old_token_is_a_conflict_and_a_gone_entry_is_deleted() {
    let (_dir, db, service) = setup();
    let detail = service
        .pass_create(&Caller::User, concert(), None)
        .await
        .expect("create");
    let id = detail.header.id.clone();
    let first = token(&detail);
    service
        .pass_update(&Caller::User, id.clone(), first.clone(), title("Concert 2"))
        .await
        .expect("first update");
    let stale = service
        .pass_update(&Caller::User, id.clone(), first, title("Concert 3"))
        .await;
    assert!(
        matches!(&stale, Err(HaexError::PasswordsConflict { reason }) if reason == "changed"),
        "{stale:?}"
    );

    db.with_connection(|c| {
        c.execute(
            "DELETE FROM haex_passwords_item_details WHERE id = ?1",
            [&id],
        )?;
        Ok(())
    })
    .expect("delete");
    let gone = service
        .pass_update(&Caller::User, id, "x".to_owned(), title("Concert 4"))
        .await;
    assert!(
        matches!(&gone, Err(HaexError::PasswordsConflict { reason }) if reason == "deleted"),
        "{gone:?}"
    );
}

#[tokio::test]
async fn the_type_of_an_entry_never_changes() {
    let (_dir, db, service) = setup();
    let pass = service
        .pass_create(&Caller::User, concert(), None)
        .await
        .expect("pass");
    let login_id = service
        .create_item(
            &Caller::User,
            &[],
            ItemInput {
                title: Some("Bank".to_owned()),
                ..ItemInput::default()
            },
            None,
        )
        .await
        .expect("login");
    // The login command makes a login.
    assert_eq!(kind_of(&db, &login_id), "login");

    // A login is not written as a pass, a pass is not written as a login.
    let as_pass = service
        .pass_update(
            &Caller::User,
            login_id,
            "x".to_owned(),
            PassPatch::default(),
        )
        .await;
    assert_eq!(refusal(&as_pass), Some("not_a_pass"), "{as_pass:?}");
    let as_login = service
        .update_item(
            &Caller::User,
            &[],
            pass.header.id.clone(),
            token(&pass),
            ItemPatch {
                title: Patch::Set("changed".to_owned()),
                ..ItemPatch::default()
            },
        )
        .await;
    assert!(
        matches!(&as_login, Err(HaexError::PassRefused { code, .. }) if code == "not_a_login"),
        "{as_login:?}"
    );

    // An entry of a type of a newer build is never written over.
    db.with_connection(|c| {
        c.execute(
            "UPDATE haex_passwords_item_details SET kind = 'payment_card' WHERE id = ?1",
            [&pass.header.id],
        )?;
        Ok(())
    })
    .expect("newer type");
    let unknown = service
        .pass_update(
            &Caller::User,
            pass.header.id.clone(),
            token(&pass),
            PassPatch::default(),
        )
        .await;
    assert_eq!(refusal(&unknown), Some("unknown_kind"), "{unknown:?}");
    assert_eq!(kind_of(&db, &pass.header.id), "payment_card");
}

#[tokio::test]
async fn a_pass_without_a_detail_row_reads_as_other_and_the_next_write_repairs_it() {
    let (_dir, db, service) = setup();
    let pass = service
        .pass_create(&Caller::User, concert(), None)
        .await
        .expect("pass");
    let id = pass.header.id.clone();
    db.with_connection(|c| {
        c.execute(
            "DELETE FROM haex_passwords_pass_details WHERE item_id = ?1",
            [&id],
        )?;
        Ok(())
    })
    .expect("lose the row");

    let read = service
        .get_item(&Caller::User, id.clone())
        .await
        .expect("read");
    assert_eq!(read.header.pass_kind.as_deref(), Some("other"));
    assert_eq!(read.header.start_at, None);
    // A pass made by hand is not marked as imported from a file (FR-030).
    assert!(!read.header.imported_from_file);

    service
        .pass_update(&Caller::User, id.clone(), token(&read), title("Repaired"))
        .await
        .expect("repair");
    assert_eq!(
        count(
            &db,
            &format!("SELECT COUNT(*) FROM haex_passwords_pass_details WHERE item_id = '{id}'")
        ),
        1
    );
}

#[tokio::test]
async fn a_kind_this_build_does_not_know_is_kept_and_written_back() {
    let (_dir, _db, service) = setup();
    let pass = service
        .pass_create(
            &Caller::User,
            PassInput {
                pass_kind: PassKind::parse("season_ticket"),
                ..PassInput::default()
            },
            None,
        )
        .await
        .expect("pass");
    assert_eq!(pass.header.pass_kind.as_deref(), Some("season_ticket"));
    let edited = service
        .pass_update(
            &Caller::User,
            pass.header.id.clone(),
            token(&pass),
            title("Renamed"),
        )
        .await
        .expect("edit");
    assert_eq!(edited.header.pass_kind.as_deref(), Some("season_ticket"));
}
