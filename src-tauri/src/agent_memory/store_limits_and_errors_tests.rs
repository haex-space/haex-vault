//! The full-memory limit, tidying, unknown pages and the error reasons.

use super::*;

#[tokio::test]
async fn a_full_memory_takes_no_new_page_but_can_be_tidied() {
    let v = vault();
    let device = v.device.to_string();
    v.db.write(move |tx| {
        for n in 0..=MAX_PAGES {
            tx.execute(
                "INSERT INTO haex_agent_memory_pages \
                 (id, title, description, body, author_kind, author_name, author_device, created_at) \
                 VALUES (?1, ?2, 'd', 'Text', 'user', '', ?3, ?4)",
                params![Uuid::new_v4().to_string(), format!("Seite {n}"), device, n as i64],
            )?;
        }
        Ok(())
    })
    .await
    .expect("seed a memory over its limit, as a sync can leave it");
    let author = Author::user(v.device);
    let full = try_write(&v, move |tx| {
        add_page(
            tx,
            &author,
            1,
            &NewPage {
                title: "Neu",
                description: "d",
                body: "",
            },
        )
    })
    .await;
    assert!(
        matches!(full, Err(MemoryError::Limit(LimitError::MemoryFull))),
        "{full:?}"
    );

    let first = pages(&v).await.remove(0);
    let (author, id) = (Author::user(v.device), first.id.clone());
    try_write(&v, move |tx| {
        change_page(
            tx,
            &author,
            2,
            &id,
            &NewPage {
                title: &first.title,
                description: "d",
                body: "Tex",
            },
        )
    })
    .await
    .expect("a shrinking change runs over the limit");
    let id = pages(&v).await.remove(0).id;
    let removed = try_write(&v, move |tx| remove_page(tx, &id)).await;
    assert!(removed.is_ok(), "a removal runs over the limit");
    assert_eq!(pages(&v).await.len(), MAX_PAGES);
}

#[tokio::test]
async fn an_unknown_page_is_not_found() {
    let v = vault();
    let author = Author::user(v.device);
    let changed = try_write(&v, move |tx| {
        change_page(
            tx,
            &author,
            1,
            "nope",
            &NewPage {
                title: "T",
                description: "d",
                body: "",
            },
        )
    })
    .await;
    assert!(matches!(changed, Err(MemoryError::NotFound)), "{changed:?}");
    let removed = try_write(&v, |tx| remove_page(tx, "nope")).await;
    assert!(matches!(removed, Err(MemoryError::NotFound)), "{removed:?}");
}

#[test]
fn the_reasons_name_the_code_and_the_field() {
    assert_eq!(MemoryError::TitleTaken.reason(), "title_taken");
    assert_eq!(
        MemoryError::Limit(LimitError::TooLong(Field::Title)).reason(),
        "too_long:title"
    );
    assert_eq!(
        MemoryError::Check(Field::Description, CheckError::LineBreak).reason(),
        "line_break:description"
    );
    assert_eq!(
        MemoryError::Check(Field::Body, CheckError::Secret).reason(),
        "secret"
    );
    assert_eq!(
        MemoryError::Limit(LimitError::MemoryFull).reason(),
        "memory_full"
    );
}
