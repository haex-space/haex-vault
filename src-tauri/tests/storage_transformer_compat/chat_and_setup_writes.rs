//! CRDT bookkeeping of chat writes, no-sync tables and the sync setup.

use super::*;

#[test]
fn chat_thread_and_message_writes() {
    let v = open_vault();
    let id = Uuid::new_v4();
    let first = message(id, None);
    let first_id = first.id;

    v.db.write(|tx| {
        chat_threads::insert_thread(tx, &thread(id))?;
        chat_messages::insert_message(tx, &first)
    })
    .expect("insert thread and message");
    let thread_hlc = assert_synced(&v.db, "chat_threads", "id = ?1", params![id.to_string()]);
    let message_hlc = assert_synced(
        &v.db,
        "chat_messages",
        "id = ?1",
        params![first_id.to_string()],
    );
    assert_eq!(
        thread_hlc, message_hlc,
        "one write is one transaction group"
    );

    // The child's `created_at` comes from a subselect in `VALUES`.
    let child = message(id, Some(first_id));
    let child_id = child.id;
    v.db.write(|tx| chat_messages::insert_message(tx, &child))
        .expect("insert child");
    assert_synced(
        &v.db,
        "chat_messages",
        "id = ?1",
        params![child_id.to_string()],
    );

    clear_dirty(&v.db);
    v.db.write(|tx| {
        chat_threads::rename_title(tx, id, "renamed")?;
        chat_threads::update_thread(tx, id, "renamed", None, Some("model"), 9)
    })
    .expect("rename and update");
    assert_synced(&v.db, "chat_threads", "id = ?1", params![id.to_string()]);

    v.db.write(|tx| chat_messages::delete_message(tx, child_id))
        .expect("delete message");
    assert_delete_marker(&v.db, "chat_messages");

    assert!(v
        .db
        .write(|tx| chat_threads::delete_thread_and_messages(tx, id))
        .expect("delete thread"));
    assert_delete_marker(&v.db, "chat_threads");
    assert_eq!(row_count(&v.db, "chat_messages"), 0);
}

#[test]
fn a_send_is_one_transaction_group() {
    let v = open_vault();
    let sent = v
        .db
        .write(|tx| persist_send_transaction(tx, "compat-key", None, "hi", None, None, "model", 3))
        .expect("persist send");
    let PersistedSend::Fresh {
        thread_id,
        user_message_id,
        ..
    } = sent
    else {
        panic!("expected a fresh send, got {sent:?}");
    };
    let thread_hlc = assert_synced(
        &v.db,
        "chat_threads",
        "id = ?1",
        params![thread_id.to_string()],
    );
    let message_hlc = assert_synced(
        &v.db,
        "chat_messages",
        "id = ?1",
        params![user_message_id.to_string()],
    );
    assert_eq!(thread_hlc, message_hlc);
}

#[test]
fn a_no_sync_table_is_written_without_crdt_bookkeeping() {
    let v = open_vault();
    let device = Uuid::new_v4();
    v.db.write(|tx| {
        wm_session::save(tx, device, &serde_json::json!({ "version": 1 }))
            .map_err(haex_crdt::Error::consumer)
    })
    .expect("save session");
    v.db.write(|tx| {
        wm_session::save(tx, device, &serde_json::json!({ "version": 2 }))
            .map_err(haex_crdt::Error::consumer)
    })
    .expect("save again through ON CONFLICT");
    assert_eq!(row_count(&v.db, "wm_sessions_no_sync"), 1);
    assert_eq!(row_count(&v.db, "haex_crdt_dirty_tables_no_sync"), 0);

    v.db.write(|tx| wm_session::delete(tx, device))
        .expect("delete session");
    let markers: i64 =
        v.db.with_connection(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM haex_deleted_rows WHERE table_name = 'wm_sessions_no_sync'",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("count delete markers");
    assert_eq!(markers, 0, "a device-local delete leaves no delete marker");
}

#[test]
fn the_sync_setup_writes_crdt_rows() {
    let v = open_vault();
    let state = haex_lib::sync::genesis::ensure_sync_state(&v.db, v.installation_uuid, true)
        .expect("sync state");
    let device = state.device_pubkey.expect("device key");

    let identity = assert_synced(&v.db, "vault_identity", "id = 1", &[]);
    let list = assert_synced(&v.db, "device_lists", "generation = 1", &[]);
    let generation = assert_synced(&v.db, "vault_key_generations", "generation = 1", &[]);
    let envelope = assert_synced(
        &v.db,
        "vault_key_envelopes",
        "recipient = ?1",
        params![device.as_slice()],
    );
    assert!(
        identity == list && list == generation && generation == envelope,
        "the whole setup is one transaction group"
    );
    assert_eq!(row_count(&v.db, "device_keys_no_sync"), 1);
    assert_eq!(row_count(&v.db, "vault_content_keys_no_sync"), 1);
}
