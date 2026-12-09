//! Tests of the kept toasts (spec 117 T013, data-model "Table `haex_message_history_no_sync`").

use std::sync::Arc;

use uuid::Uuid;

use super::*;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::vault_gate::{VaultDb, VaultGate};

const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 24 * 60 * 60 * 1000;

fn vault() -> (tempfile::TempDir, VaultDb, Uuid) {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .unwrap()[0]
        .vault_device_uuid;
    (dir, vault, device)
}

fn toast(id: &str, at: i64) -> MessageHistoryToast {
    MessageHistoryToast {
        id: id.to_owned(),
        kind: MessageHistoryKind::Error,
        title: format!("title {id}"),
        description: Some(format!("text {id}")),
        origin: "Dateien".to_owned(),
        first_at: at,
        last_at: at,
        repeats: 1,
    }
}

fn put(vault: &VaultDb, device: Uuid, toast: MessageHistoryToast) {
    vault
        .write_blocking(move |tx| upsert(tx, device, &toast))
        .expect("upsert");
}

fn page(vault: &VaultDb, device: Uuid, bound: Bound, limit: u32) -> Vec<MessageHistoryEntry> {
    vault
        .read_blocking(move |q| list_page(q, device, NOW, &bound, limit))
        .expect("list")
}

fn keys(entries: &[MessageHistoryEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.key.as_str()).collect()
}

fn all(vault: &VaultDb, device: Uuid) -> Vec<MessageHistoryEntry> {
    page(vault, device, Bound::Newest, 1_000)
}

#[test]
fn an_upsert_inserts_and_then_replaces_by_id() {
    let (_dir, vault, device) = vault();
    put(&vault, device, toast("a", NOW - 1_000));
    let first = all(&vault, device);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].source, MessageHistorySource::Toast);
    assert_eq!(first[0].key, "a");
    assert_eq!(first[0].at, NOW - 1_000);
    assert_eq!(first[0].first_at, Some(NOW - 1_000));
    assert_eq!(first[0].kind, MessageHistoryKind::Error);
    assert_eq!(first[0].level, None);
    assert_eq!(first[0].origin, "Dateien");
    assert_eq!(first[0].title, "title a");
    assert_eq!(first[0].text.as_deref(), Some("text a"));
    assert_eq!(first[0].repeats, Some(1));

    let mut changed = toast("a", NOW - 1_000);
    changed.kind = MessageHistoryKind::Success;
    changed.title = "done".to_owned();
    changed.description = None;
    changed.last_at = NOW - 500;
    changed.repeats = 3;
    put(&vault, device, changed);
    let after = all(&vault, device);
    assert_eq!(after.len(), 1, "the same id is one row: {after:?}");
    assert_eq!(after[0].kind, MessageHistoryKind::Success);
    assert_eq!(after[0].title, "done");
    assert_eq!(after[0].text, None);
    assert_eq!(after[0].at, NOW - 500);
    assert_eq!(after[0].first_at, Some(NOW - 1_000), "the first time stays");
    assert_eq!(after[0].repeats, Some(3));
}

#[test]
fn repeats_and_the_last_time_only_grow() {
    let (_dir, vault, device) = vault();
    let mut later = toast("a", NOW - 5_000);
    later.last_at = NOW - 1_000;
    later.repeats = 4;
    put(&vault, device, later);
    let mut stale = toast("a", NOW - 5_000);
    stale.last_at = NOW - 3_000;
    stale.repeats = 2;
    stale.title = "a late update".to_owned();
    put(&vault, device, stale);
    let row = &all(&vault, device)[0];
    assert_eq!(row.at, NOW - 1_000);
    assert_eq!(row.repeats, Some(4));
    assert_eq!(row.title, "a late update", "the texts are replaced");
}

#[test]
fn an_unknown_kind_is_refused() {
    let refused = serde_json::from_value::<MessageHistoryToast>(serde_json::json!({
        "id": "a", "kind": "fatal", "title": "t", "description": null, "origin": "o",
        "firstAt": 1, "lastAt": 1, "repeats": 1,
    }));
    assert!(refused.is_err(), "{refused:?}");
    let (_dir, vault, device) = vault();
    let stored = vault.write_blocking(move |tx| {
        tx.execute(
            "INSERT INTO haex_message_history_no_sync \
             (id, vault_device_uuid, kind, title, description, origin, first_at, last_at, repeats) \
             VALUES ('x', ?1, 'fatal', 't', NULL, 'o', ?2, ?2, 1)",
            haex_crdt::rusqlite::params![device.to_string(), NOW],
        )
    });
    stored.expect("a row written by hand");
    assert!(
        all(&vault, device).is_empty(),
        "a row of no kind is not listed"
    );
}

#[test]
fn a_text_over_8_kib_is_cut_with_the_mark_of_the_log() {
    let (_dir, vault, device) = vault();
    let mut long = toast("a", NOW);
    long.title = "ü".repeat(MAX_TEXT);
    long.description = Some("x".repeat(MAX_TEXT + 1));
    put(&vault, device, long);
    let row = &all(&vault, device)[0];
    assert!(row.title.len() <= MAX_TEXT, "{}", row.title.len());
    assert!(row.title.ends_with(" …[cut]"));
    assert!(row
        .title
        .trim_end_matches(" …[cut]")
        .chars()
        .all(|c| c == 'ü'));
    let text = row.text.as_deref().unwrap();
    assert!(text.len() <= MAX_TEXT);
    assert!(text.ends_with(" …[cut]"));

    let mut exact = toast("b", NOW);
    exact.title = "y".repeat(MAX_TEXT);
    put(&vault, device, exact);
    let rows = all(&vault, device);
    let exact = rows.iter().find(|e| e.key == "b").unwrap();
    assert_eq!(
        exact.title.len(),
        MAX_TEXT,
        "a text at the limit stays whole"
    );
}

#[test]
fn pruning_drops_old_rows_and_rows_beyond_500_of_this_device_only() {
    let (_dir, vault, device) = vault();
    let other = Uuid::new_v4();
    put(&vault, device, toast("old", NOW - 31 * DAY));
    put(&vault, other, toast("other-old", NOW - 31 * DAY));
    vault
        .write_blocking(move |tx| {
            for n in 0..(MAX_ROWS + 3) {
                upsert(tx, device, &toast(&format!("n{n:04}"), NOW - 10 * DAY + n))?;
            }
            Ok(())
        })
        .unwrap();
    let pruned = vault
        .write_blocking(move |tx| prune(tx, device, NOW))
        .unwrap();
    assert_eq!(pruned, 4, "the old row and the three oldest beyond 500");
    let left = all(&vault, device);
    assert_eq!(left.len(), MAX_ROWS as usize);
    assert_eq!(left.last().unwrap().key, "n0003", "the newest 500 stay");
    assert_eq!(left.first().unwrap().key, format!("n{:04}", MAX_ROWS + 2));
    let others = vault
        .read_blocking(move |q| list_page(q, other, NOW, &Bound::Newest, 10))
        .unwrap();
    assert!(others.is_empty(), "too old to list");
    let other_rows: i64 = vault
        .read_blocking(move |q| {
            Ok(q.query_row(
                "SELECT COUNT(*) FROM haex_message_history_no_sync WHERE vault_device_uuid = ?1",
                haex_crdt::rusqlite::params![other.to_string()],
                |r| r.get(0),
            )?
            .unwrap_or(0))
        })
        .unwrap();
    assert_eq!(other_rows, 1, "rows of another device stay");
}

#[test]
fn a_listing_shows_this_device_newest_first_and_never_a_row_past_30_days() {
    let (_dir, vault, device) = vault();
    put(&vault, device, toast("past", NOW - 30 * DAY - 1));
    put(&vault, device, toast("edge", NOW - 30 * DAY));
    put(&vault, device, toast("new", NOW - 1));
    put(&vault, device, toast("mid", NOW - DAY));
    put(&vault, Uuid::new_v4(), toast("elsewhere", NOW - 2));
    assert_eq!(keys(&all(&vault, device)), ["new", "mid", "edge"]);
    let oldest = vault
        .read_blocking(move |q| oldest(q, device, NOW))
        .unwrap();
    assert_eq!(oldest, Some(NOW - 30 * DAY));
    let window = vault
        .read_blocking(move |q| list_window(q, device, NOW, NOW - 31 * DAY, NOW - DAY, 10))
        .unwrap();
    assert_eq!(
        keys(&window),
        ["mid", "edge"],
        "the window, both ends included"
    );
}

#[test]
fn a_cursor_pages_older_and_newer_without_gaps_or_doubles() {
    let (_dir, vault, device) = vault();
    // Two pairs share a time: the key breaks the tie.
    for (id, at) in [
        ("a", NOW - 50),
        ("b", NOW - 40),
        ("c", NOW - 40),
        ("d", NOW - 30),
        ("e", NOW - 20),
        ("f", NOW - 20),
    ] {
        put(&vault, device, toast(id, at));
    }
    let first = page(&vault, device, Bound::Newest, 2);
    assert_eq!(keys(&first), ["f", "e"]);
    let second = page(&vault, device, Bound::OlderThan(first[1].cursor()), 2);
    assert_eq!(keys(&second), ["d", "c"]);
    let third = page(&vault, device, Bound::OlderThan(second[1].cursor()), 2);
    assert_eq!(keys(&third), ["b", "a"]);
    assert!(page(&vault, device, Bound::OlderThan(third[1].cursor()), 2).is_empty());

    let newer = page(&vault, device, Bound::NewerThan(third[0].cursor()), 3);
    assert_eq!(keys(&newer), ["c", "d", "e"], "nearest first");
    // An empty source and key sort before every entry of that time.
    let from_time = MessageHistoryCursor {
        at: NOW - 40,
        source: String::new(),
        key: String::new(),
    };
    let newer = page(&vault, device, Bound::NewerThan(from_time), 10);
    assert_eq!(keys(&newer), ["b", "c", "d", "e", "f"]);
    // A cursor of another source at the same time: "log" sorts before "toast".
    let log_cursor = MessageHistoryCursor {
        at: NOW - 40,
        source: "log".to_owned(),
        key: "zzz".to_owned(),
    };
    assert_eq!(
        keys(&page(
            &vault,
            device,
            Bound::OlderThan(log_cursor.clone()),
            10
        )),
        ["a"]
    );
    assert_eq!(
        keys(&page(&vault, device, Bound::NewerThan(log_cursor), 10)),
        ["b", "c", "d", "e", "f"]
    );
}
