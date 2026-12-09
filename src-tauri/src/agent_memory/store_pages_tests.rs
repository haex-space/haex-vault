//! Authorship, title matching, list order and the resolution of doubled titles of memory pages.

use super::*;

#[tokio::test]
async fn a_page_keeps_its_author_and_a_change_its_changer() {
    let v = vault();
    let page = add(&v, "Bernd Krause", "Steuerberater", "Text", 10).await;
    assert_eq!(page.author_kind, "user");
    assert_eq!(page.author_key, None);
    assert_eq!(page.author_name, "");
    assert_eq!(page.author_device, v.device.to_string());
    assert_eq!(page.created_at, 10);
    assert_eq!(page.changed_at, None);

    let (id, writer) = (page.id.clone(), model(v.device));
    let changed = try_write(&v, move |tx| {
        change_page(
            tx,
            &writer,
            20,
            &id,
            &NewPage {
                title: "Bernd Krause",
                description: "Steuerberater seit 2020",
                body: "Neuer Text",
            },
        )
    })
    .await
    .expect("changed");
    assert_eq!(changed.author_kind, "user", "the author stays");
    assert_eq!(changed.changed_kind.as_deref(), Some("model"));
    assert_eq!(changed.changed_key.as_deref(), Some("model:p1:qwen"));
    assert_eq!(changed.changed_name.as_deref(), Some("Qwen3.5 4B"));
    assert_eq!(changed.changed_at, Some(20));
    assert_eq!(changed.body, "Neuer Text");
}

#[tokio::test]
async fn a_title_is_taken_without_case_and_spaces_but_a_page_keeps_its_own() {
    let v = vault();
    let first = add(&v, "Bernd Krause", "Steuerberater", "", 1).await;
    add(&v, "Mail-Stil", "Wie ich Mails schreibe", "", 2).await;
    let author = Author::user(v.device);
    let again = try_write(&v, move |tx| {
        add_page(
            tx,
            &author,
            3,
            &NewPage {
                title: "  bernd KRAUSE ",
                description: "Doppelt",
                body: "",
            },
        )
    })
    .await;
    assert!(matches!(again, Err(MemoryError::TitleTaken)), "{again:?}");

    let (author, id) = (Author::user(v.device), first.id.clone());
    let renamed = try_write(&v, move |tx| {
        change_page(
            tx,
            &author,
            4,
            &id,
            &NewPage {
                title: "mail-stil",
                description: "x",
                body: "",
            },
        )
    })
    .await;
    assert!(
        matches!(renamed, Err(MemoryError::TitleTaken)),
        "{renamed:?}"
    );

    let (author, id) = (Author::user(v.device), first.id.clone());
    let same = try_write(&v, move |tx| {
        change_page(
            tx,
            &author,
            5,
            &id,
            &NewPage {
                title: "BERND krause",
                description: "Steuerberater",
                body: "",
            },
        )
    })
    .await;
    assert!(
        same.is_ok(),
        "a page may keep or recase its own title: {same:?}"
    );
}

#[tokio::test]
async fn the_list_is_changed_last_first() {
    let v = vault();
    let a = add(&v, "A", "a", "", 10).await;
    let b = add(&v, "B", "b", "", 20).await;
    add(&v, "C", "c", "", 15).await;
    let (author, id) = (Author::user(v.device), a.id.clone());
    try_write(&v, move |tx| {
        change_page(
            tx,
            &author,
            30,
            &id,
            &NewPage {
                title: "A",
                description: "a",
                body: "neu",
            },
        )
    })
    .await
    .expect("changed");
    let titles: Vec<String> = pages(&v).await.into_iter().map(|p| p.title).collect();
    assert_eq!(titles, vec!["A", "B", "C"]);
    assert_eq!(b.last_change(), 20);
}

#[tokio::test]
async fn a_doubled_title_resolves_to_the_page_changed_last_and_names_the_other() {
    let v = vault();
    let older = add(&v, "Bernd Krause", "Älter", "", 10).await;
    let device = v.device.to_string();
    v.db.write(move |tx| {
        tx.execute(
            "INSERT INTO haex_agent_memory_pages \
             (id, title, description, body, author_kind, author_name, author_device, created_at) \
             VALUES (?1, 'bernd krause', 'Neuer', '', 'user', '', ?2, 50)",
            params![Uuid::new_v4().to_string(), device],
        )?;
        Ok(())
    })
    .await
    .expect("seed");
    let found =
        v.db.read(|q| by_title(q, "Bernd Krause"))
            .await
            .expect("read")
            .expect("found");
    assert_eq!(found.page.description, "Neuer");
    assert_eq!(
        found.also.as_ref().map(|p| p.id.as_str()),
        Some(older.id.as_str())
    );
    let missing = v.db.read(|q| by_title(q, "Niemand")).await.expect("read");
    assert!(missing.is_none());
}
