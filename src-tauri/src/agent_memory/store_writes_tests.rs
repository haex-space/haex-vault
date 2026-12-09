//! The checks every write passes and how additions append to or create a page.

use super::*;

#[tokio::test]
async fn every_write_is_checked() {
    let v = vault();
    v.db.write(|tx| {
        tx.execute(
            "INSERT INTO haex_passwords_item_details (id, title, password) \
             VALUES ('w', 'WLAN', 'hunter2hunter2')",
            params![],
        )?;
        Ok(())
    })
    .await
    .expect("seed the password manager");
    let author = Author::user(v.device);
    let secret = try_write(&v, move |tx| {
        add_page(
            tx,
            &author,
            1,
            &NewPage {
                title: "WLAN",
                description: "Zuhause",
                body: "Mein WLAN-Passwort ist hunter2hunter2",
            },
        )
    })
    .await;
    assert!(
        matches!(
            secret,
            Err(MemoryError::Check(Field::Body, CheckError::Secret))
        ),
        "{secret:?}"
    );
    let author = Author::user(v.device);
    let long = try_write(&v, move |tx| {
        add_page(
            tx,
            &author,
            1,
            &NewPage {
                title: "Lang",
                description: "Zu lang",
                body: &"a".repeat(BODY_MAX_CHARS + 1),
            },
        )
    })
    .await;
    assert!(
        matches!(
            long,
            Err(MemoryError::Limit(LimitError::TooLong(Field::Body)))
        ),
        "{long:?}"
    );
    let author = Author::user(v.device);
    let empty = try_write(&v, move |tx| {
        add_page(
            tx,
            &author,
            1,
            &NewPage {
                title: "Leer",
                description: " ",
                body: "",
            },
        )
    })
    .await;
    assert!(
        matches!(
            empty,
            Err(MemoryError::Check(Field::Description, CheckError::Empty))
        ),
        "{empty:?}"
    );
    assert!(pages(&v).await.is_empty(), "nothing refused was stored");

    let author = model(v.device);
    let page = try_write(&v, move |tx| {
        append(tx, &author, 2, "WLAN", "Router im Flur", Some("Zuhause"))
    })
    .await
    .expect("a text without a secret is stored");
    assert!(page.1);
    let author = model(v.device);
    let appended = try_write(&v, move |tx| {
        append(
            tx,
            &author,
            3,
            "WLAN",
            "Le mot de passe: hunter2hunter2",
            None,
        )
    })
    .await;
    assert!(
        matches!(
            appended,
            Err(MemoryError::Check(Field::Body, CheckError::Secret))
        ),
        "a value of the password manager is refused in any language: {appended:?}"
    );

    v.db.write(|tx| {
        tx.execute(
            "INSERT INTO haex_passwords_item_details (id, title, password) VALUES \
             ('spaces', 'Whitespace', ?1), ('paragraph', 'Multiline', ?2)",
            params![" padded ", "Router im Flur\n\nNächster Absatz"],
        )?;
        Ok(())
    })
    .await
    .expect("seed passwords containing whitespace");

    add(&v, "Exact", "Whitespace matters", "padded", 4).await;
    let author = model(v.device);
    let appended = try_write(&v, move |tx| {
        append(tx, &author, 5, "WLAN", "Nächster Absatz", None)
    })
    .await;
    assert!(matches!(
        appended,
        Err(MemoryError::Check(Field::Body, CheckError::Secret))
    ));
    assert!(pages(&v)
        .await
        .iter()
        .any(|page| page.title == "WLAN" && page.body == "Router im Flur"));
}

#[tokio::test]
async fn an_addition_appends_a_paragraph_or_creates_the_page() {
    let v = vault();
    let author = model(v.device);
    let created = try_write(&v, move |tx| {
        append(tx, &author, 1, "Mail-Stil", "Kurz und ohne Anrede.", None)
    })
    .await;
    assert!(
        matches!(created, Err(MemoryError::DescriptionNeeded)),
        "{created:?}"
    );

    let author = model(v.device);
    let (page, was_new) = try_write(&v, move |tx| {
        append(
            tx,
            &author,
            2,
            "Mail-Stil",
            "Kurz und ohne Anrede.",
            Some("Wie ich Mails beantworte"),
        )
    })
    .await
    .expect("created");
    assert!(was_new);
    assert_eq!(page.author_name, "Qwen3.5 4B");

    let author = model(v.device);
    let (page, was_new) = try_write(&v, move |tx| {
        append(
            tx,
            &author,
            3,
            "mail-stil",
            "Grußformel: Viele Grüße.",
            None,
        )
    })
    .await
    .expect("appended");
    assert!(!was_new);
    assert_eq!(
        page.body,
        "Kurz und ohne Anrede.\n\nGrußformel: Viele Grüße."
    );
    assert_eq!(page.changed_at, Some(3));

    let author = model(v.device);
    let over = try_write(&v, move |tx| {
        append(
            tx,
            &author,
            4,
            "Mail-Stil",
            &"x".repeat(BODY_MAX_CHARS),
            None,
        )
    })
    .await;
    assert!(
        matches!(over, Err(MemoryError::Limit(LimitError::PageTooLong))),
        "{over:?}"
    );
}
