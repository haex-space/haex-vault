//! Pulls in several steps and a vault that closes during a pull.

use super::*;

#[test]
fn more_groups_than_one_step_all_arrive() {
    let (a, b) = (Device::new(), Device::new());
    let count = APPLY_CHUNK * 2 + 3;
    for i in 0..count {
        write_thread(&a, &format!("t{i}"), "chat");
    }

    b.pull_from(&a);

    let arrived = query::read(b.db(), |r| {
        r.query_row("SELECT COUNT(*) FROM chat_threads", &[], |row| {
            row.get::<_, i64>(0)
        })
    })
    .expect("count");
    assert_eq!(arrived, Some(i64::try_from(count).expect("count")));
    assert!(!progress::has_more(
        &a.replica.progress().expect("a"),
        &b.replica.progress().expect("b")
    ));
}

#[test]
fn rows_whose_cells_span_a_step_boundary_arrive() {
    let (a, b) = (Device::new(), Device::new());
    // Each row is created in one group and gets its title from a later one, because the change
    // overwrote it. The rows overlap, so wherever a step would end, it ends inside one of them.
    write_thread(&a, "r0", "first");
    for i in 1..APPLY_CHUNK {
        write_thread(&a, &format!("r{i}"), "first");
        write_thread(&a, &format!("r{}", i - 1), "second");
    }

    b.pull_from(&a);

    for i in 0..APPLY_CHUNK - 1 {
        assert_eq!(title(&b, &format!("r{i}")), Some("second".into()), "r{i}");
    }
}

#[test]
fn a_closing_vault_applies_nothing_and_keeps_its_progress() {
    let a = Device::new();
    let gate = crate::vault_gate::VaultGate::new();
    let b = Device::with_gate(gate.clone());
    write_thread(&a, "late", "not applied");
    let before = b.replica.progress().expect("progress");
    assert!(gate.request_close());

    let result = b.try_pull_from(&a, 1024 * 1024);

    assert!(
        matches!(result, Err(InboundError::Closing(_))),
        "{result:?}"
    );
    assert_eq!(title(&b, "late"), None);
    assert_eq!(b.replica.progress().expect("progress"), before);
}

#[test]
fn a_close_between_steps_keeps_what_was_applied_and_the_next_pull_fetches_the_rest() {
    let a = Device::new();
    let count = APPLY_CHUNK * 2;
    for i in 0..count {
        write_thread(&a, &format!("t{i}"), "chat");
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Arc::new(open_vault(dir.path()));
    let gate = crate::vault_gate::VaultGate::new();
    let closing = Replica::tracked(Arc::clone(&db), gate.clone());
    let before = closing.progress().expect("progress");
    let threads = || {
        query::read(&db, |r| {
            r.query_row("SELECT COUNT(*) FROM chat_threads", &[], |row| {
                row.get::<_, i64>(0)
            })
        })
        .expect("count")
        .unwrap_or_default()
    };
    AFTER_STEP.set(Some(Box::new(move || {
        gate.request_close();
    })));

    let result = pull_into(&closing, &a, 64 * 1024 * 1024);
    AFTER_STEP.set(None);

    assert!(
        matches!(result, Err(InboundError::Closing(_))),
        "{result:?}"
    );
    let applied = threads();
    assert!(
        applied > 0 && applied < i64::try_from(count).expect("count"),
        "{applied}"
    );
    // The crate keeps the progress of what an applied step covers, and no more.
    let kept = closing.progress().expect("progress");
    assert_ne!(kept, before);
    assert!(progress::has_more(&a.replica.progress().expect("a"), &kept));

    // The next session of the same vault fetches the rest.
    pull_into(&Replica::new(Arc::clone(&db)), &a, PAGE_BUDGET).expect("pull");
    assert_eq!(threads(), i64::try_from(count).expect("count"));
}

#[test]
fn a_close_during_the_last_step_stops_the_pull_before_it_finishes() {
    let a = Device::new();
    write_thread(&a, "t0", "chat");
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Arc::new(open_vault(dir.path()));
    let gate = crate::vault_gate::VaultGate::new();
    let closing = Replica::tracked(Arc::clone(&db), gate.clone());
    AFTER_STEP.set(Some(Box::new(move || {
        gate.request_close();
    })));

    // One step on the last page: no later loop turn would notice the close.
    let result = pull_into(&closing, &a, PAGE_BUDGET);
    AFTER_STEP.set(None);

    assert!(
        matches!(result, Err(InboundError::Closing(_))),
        "{result:?}"
    );
}

#[tokio::test]
async fn the_close_waits_for_held_work() {
    let gate = crate::vault_gate::VaultGate::new();
    let device = Device::with_gate(gate.clone());
    let held = device.replica.hold().expect("open vault");
    let waiting = tokio::spawn({
        let gate = gate.clone();
        async move {
            gate.drain_with(
                std::time::Duration::from_millis(10),
                std::time::Duration::from_secs(5),
            )
            .await
        }
    });
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(!waiting.is_finished(), "the drain waits while work is held");
    assert!(device.replica.hold().is_err(), "no new work once closing");

    drop(held);

    assert_eq!(
        waiting.await.expect("drain"),
        crate::vault_gate::DrainOutcome::DrainedAfterAbort
    );
}

#[test]
fn blob_credentials_arrive_as_blobs() {
    let (a, b) = (Device::new(), Device::new());
    let credentials: Vec<u8> = vec![0, 159, 146, 150, 255];
    a.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO providers (id, kind, name, credentials, created_at) \
                 VALUES ('p1', 'api_key', 'Key', ?1, 1)",
                params![credentials],
            )?;
            Ok(())
        })
        .expect("provider");

    b.pull_from(&a);

    let (kind, bytes): (String, Vec<u8>) = query::read(b.db(), |r| {
        r.query_row(
            "SELECT typeof(credentials), credentials FROM providers WHERE id = 'p1'",
            &[],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map(|row| row.expect("row"))
    })
    .expect("read provider");
    assert_eq!(kind, "blob");
    assert_eq!(bytes, credentials);
}

#[test]
fn the_device_list_and_key_envelopes_travel_like_any_table() {
    let (a, b) = (Device::new(), Device::new());
    crate::sync::genesis::ensure_sync_state(a.db(), Uuid::new_v4(), true).expect("genesis");

    b.pull_from(&a);

    for table in [
        "vault_identity",
        "device_lists",
        "vault_key_generations",
        "vault_key_envelopes",
    ] {
        let count = |device: &Device| -> i64 {
            query::read(device.db(), |r| {
                r.query_row(&format!("SELECT COUNT(*) FROM {table}"), &[], |row| {
                    row.get(0)
                })
                .map(|n| n.unwrap_or(0))
            })
            .expect("count")
        };
        assert_eq!(count(&b), count(&a), "{table}");
        assert!(count(&b) > 0, "{table}");
    }
    let secrets: i64 = query::read(b.db(), |r| {
        r.query_row(
            "SELECT COUNT(*) FROM vault_identity_secret_no_sync",
            &[],
            |row| row.get(0),
        )
        .map(|n| n.unwrap_or(0))
    })
    .expect("count secrets");
    assert_eq!(secrets, 0, "the vault secret never travels");
}
