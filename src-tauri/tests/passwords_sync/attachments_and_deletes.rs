//! Attachments across devices, and deletes of entries with children and their markers.

use super::*;

#[tokio::test]
async fn the_same_file_attached_on_two_devices_is_one_binary() {
    let (a, b) = (Dev::new(), Dev::new());
    let dir = tempfile::tempdir().expect("dir");
    let first = create(&a, full_item("On A", &[])).await;
    let second = create(&b, full_item("On B", &[])).await;
    attach(&a, dir.path(), &first, "same.txt", b"the same bytes").await;
    attach(&b, dir.path(), &second, "copy.txt", b"the same bytes").await;
    settle(&a, &b);
    for dev in [&a, &b] {
        assert_eq!(
            dev.count("SELECT COUNT(*) FROM haex_passwords_binaries"),
            1,
            "one binary row"
        );
        assert_eq!(
            dev.count("SELECT COUNT(*) FROM haex_passwords_item_binaries"),
            2,
            "two links"
        );
    }
}

#[tokio::test]
async fn an_attachment_of_25_mib_arrives_complete() {
    let (a, b) = (Dev::new(), Dev::new());
    let dir = tempfile::tempdir().expect("dir");
    let id = create(&a, full_item("Big", &[])).await;
    let bytes: Vec<u8> = (0..ATTACHMENT_LIMIT_BYTES as usize)
        .map(|i| (i % 253) as u8)
        .collect();
    attach(&a, dir.path(), &id, "big.bin", &bytes).await;
    settle(&a, &b);
    let detail = b
        .service
        .get_item(&Caller::User, id.clone())
        .await
        .expect("on B");
    assert_eq!(detail.attachments.len(), 1);
    assert_eq!(detail.attachments[0].size, ATTACHMENT_LIMIT_BYTES);
    let saved = dir.path().join("saved.bin");
    b.service
        .attachment_save(
            &Caller::User,
            detail.attachments[0].id.clone(),
            Paths,
            chosen(&saved),
        )
        .await
        .expect("save on B");
    assert_eq!(std::fs::read(&saved).expect("read"), bytes);
}

#[tokio::test]
async fn deleting_an_entry_with_children_removes_every_row_on_the_other_device() {
    let (a, b) = (Dev::new(), Dev::new());
    let dir = tempfile::tempdir().expect("dir");
    let id = entry_with_children(&a, dir.path()).await;
    settle(&a, &b);
    assert!(
        row_counts(&b).iter().take(6).all(|n| *n > 0),
        "B has the children: {:?}",
        row_counts(&b)
    );
    a.service
        .trash_targets(&Caller::User, item_target(&id))
        .await
        .expect("trash");
    a.service
        .delete_permanently(&Caller::User, item_target(&id), false)
        .await
        .expect("delete");
    settle(&a, &b);
    for dev in [&a, &b] {
        assert!(
            row_counts(dev).iter().all(|n| *n == 0),
            "no row is left: {:?}",
            row_counts(dev)
        );
    }
    // One marker per removed row, as the sync needs them.
    assert_eq!(a.markers("haex_passwords_item_tags"), 2);
    assert_eq!(a.markers("haex_passwords_item_key_values"), 1);
    assert_eq!(a.markers("haex_passwords_item_binaries"), 1);
}

#[tokio::test]
async fn an_older_state_that_arrives_after_the_delete_does_not_bring_the_entry_back() {
    let (a, b) = (Dev::new(), Dev::new());
    let dir = tempfile::tempdir().expect("dir");
    let id = entry_with_children(&a, dir.path()).await;
    pull(&a, &b);
    a.service
        .trash_targets(&Caller::User, item_target(&id))
        .await
        .expect("trash");
    a.service
        .delete_permanently(&Caller::User, item_target(&id), false)
        .await
        .expect("delete");
    // B still holds the old state and offers it to A first; A has already deleted it.
    pull(&b, &a);
    assert!(
        row_counts(&a).iter().all(|n| *n == 0),
        "A: {:?}",
        row_counts(&a)
    );
    pull(&a, &b);
    assert!(
        row_counts(&b).iter().all(|n| *n == 0),
        "B: {:?}",
        row_counts(&b)
    );
}

#[tokio::test]
async fn a_parent_delete_alone_cascades_with_a_marker_for_every_child() {
    // The plan assumed that deleting only the parent row might leave the children on other devices,
    // because a remote delete is applied without foreign keys. What holds (measured): the local
    // foreign-key cascade fires the delete triggers of the children, so every child row gets its
    // own marker and the other device removes it too. The service deletes children first anyway;
    // this test keeps the finding from silently changing with a haex-crdt update.
    let (a, b) = (Dev::new(), Dev::new());
    let id = create(&a, full_item("Cascade", &["x"])).await;
    settle(&a, &b);
    assert_eq!(
        b.count("SELECT COUNT(*) FROM haex_passwords_item_key_values"),
        1
    );
    a.db()
        .write(|tx| {
            tx.execute(
                "DELETE FROM haex_passwords_item_details WHERE id = ?1",
                params![id],
            )
        })
        .expect("delete the parent only");
    assert_eq!(
        a.count("SELECT COUNT(*) FROM haex_passwords_item_key_values"),
        0
    );
    assert_eq!(
        a.markers("haex_passwords_item_key_values"),
        1,
        "the cascade writes the child's marker"
    );
    settle(&a, &b);
    assert_eq!(
        b.count("SELECT COUNT(*) FROM haex_passwords_item_key_values"),
        0
    );
    assert_eq!(b.count("SELECT COUNT(*) FROM haex_passwords_item_tags"), 0);
}
