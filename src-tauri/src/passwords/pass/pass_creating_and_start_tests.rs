//! Creating a pass and validating its start date or moment.

use super::*;

#[tokio::test]
async fn creating_a_pass_writes_every_part_and_one_state() {
    let (_dir, db, service) = setup();
    let folder = db
        .write(|tx| {
            groups::create_group(
                tx,
                "Tickets",
                None,
                None,
                None,
                Some(crate::passwords::WALLET_GROUP_ID),
            )
            .map_err(Into::into)
        })
        .expect("folder");
    let detail = service
        .pass_create(&Caller::User, concert(), Some(folder.clone()))
        .await
        .expect("create");

    assert_eq!(detail.header.kind, EntryType::Pass);
    assert_eq!(detail.header.pass_kind.as_deref(), Some("ticket"));
    assert_eq!(
        detail.header.start_at.as_deref(),
        Some("2026-11-14T20:00:00.000Z")
    );
    assert_eq!(detail.header.start_zone.as_deref(), Some("Europe/London"));
    assert_eq!(detail.header.start_date, None);
    assert_eq!(detail.header.group_id.as_deref(), Some(folder.as_str()));
    assert_eq!(
        detail
            .header
            .tags
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["Ticket"]
    );
    assert_eq!(detail.key_values.len(), 1);
    assert_eq!(detail.header.expires_at.as_deref(), Some("2026-11-15"));
    // The header carries no code, in any field.
    assert!(!format!("{detail:?}").contains(MARKER));

    let id = detail.header.id.clone();
    // The login columns of a pass are empty.
    let login_columns: (Option<String>, Option<String>, Option<String>) = db
        .with_connection(|c| {
            Ok(c.query_row(
                "SELECT username, password, otp_secret FROM haex_passwords_item_details \
                 WHERE id = ?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?)
        })
        .expect("login columns");
    assert_eq!(login_columns, (None, None, None));
    assert_eq!(stands(&db, &id), 1, "one state, already with the codes");

    let codes = service
        .pass_codes(&Caller::User, id.clone())
        .await
        .expect("codes");
    assert_eq!(
        codes
            .iter()
            .map(|c| (c.format.as_str(), c.position))
            .collect::<Vec<_>>(),
        [("qr", 0), ("code128", 1)]
    );
    assert_eq!(codes[0].value, MARKER);
}

#[tokio::test]
async fn the_start_is_a_date_or_a_moment_never_both() {
    let (_dir, _db, service) = setup();
    let detail = service
        .pass_create(&Caller::User, concert(), None)
        .await
        .expect("create");
    let id = detail.header.id.clone();

    let on_a_date = service
        .pass_update(
            &Caller::User,
            id.clone(),
            token(&detail),
            PassPatch {
                start: Patch::Set(Start::Date {
                    date: "2026-12-24".to_owned(),
                }),
                ..PassPatch::default()
            },
        )
        .await
        .expect("a date");
    assert_eq!(on_a_date.header.start_date.as_deref(), Some("2026-12-24"));
    assert_eq!(
        (&on_a_date.header.start_at, &on_a_date.header.start_zone),
        (&None, &None)
    );

    let at_a_moment = service
        .pass_update(
            &Caller::User,
            id.clone(),
            token(&on_a_date),
            PassPatch {
                start: Patch::Set(Start::At {
                    at: "2026-12-24T18:30:00+01:00".to_owned(),
                    zone: "+01:00".to_owned(),
                }),
                ..PassPatch::default()
            },
        )
        .await
        .expect("a moment");
    assert_eq!(at_a_moment.header.start_date, None);
    assert_eq!(
        at_a_moment.header.start_at.as_deref(),
        Some("2026-12-24T17:30:00.000Z")
    );
    assert_eq!(at_a_moment.header.start_zone.as_deref(), Some("+01:00"));

    let none = service
        .pass_update(
            &Caller::User,
            id,
            token(&at_a_moment),
            PassPatch {
                start: Patch::Clear,
                ..PassPatch::default()
            },
        )
        .await
        .expect("cleared");
    assert_eq!(
        (
            none.header.start_date,
            none.header.start_at,
            none.header.start_zone
        ),
        (None, None, None)
    );
}

#[tokio::test]
async fn a_start_that_is_no_date_or_moment_is_refused() {
    let (_dir, _db, service) = setup();
    for start in [
        Start::Date {
            date: "2026-02-30".to_owned(),
        },
        Start::Date {
            date: "tomorrow".to_owned(),
        },
        Start::At {
            at: "soon".to_owned(),
            zone: "Europe/London".to_owned(),
        },
        // A day that does not exist must not roll over into the next month.
        Start::At {
            at: "2026-02-30T20:00:00Z".to_owned(),
            zone: "Europe/London".to_owned(),
        },
        Start::At {
            at: "2026-11-14T20:00:00Z".to_owned(),
            zone: "  ".to_owned(),
        },
    ] {
        let result = service
            .pass_create(
                &Caller::User,
                PassInput {
                    start: Some(start),
                    ..PassInput::default()
                },
                None,
            )
            .await;
        assert!(
            matches!(result, Err(HaexError::InvalidInput { .. })),
            "{result:?}"
        );
    }
}
