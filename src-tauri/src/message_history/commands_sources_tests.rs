//! Tests of the list, the neighbours and the reach over all three sources (spec 117 T026): seeded
//! toasts and extension entries, and a log in a temporary folder.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use haex_crdt::rusqlite::params;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use log::Level;

use super::*;
use crate::diagnostic_log::rotation::FILE_NAME;
use crate::diagnostic_log::sink::format_record;
use crate::message_history::types::{MessageHistoryCursor, MessageHistoryKind};
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::vault_gate::VaultGate;

const EXT_ID: &str = "11111111-2222-3333-4444-555555555555";

struct Fixture {
    _dir: tempfile::TempDir,
    _gate: VaultGate,
    db: VaultDb,
    device: Uuid,
    logs: tempfile::TempDir,
    /// A moment in local time, so the log lines can carry it.
    base: DateTime,
}

impl Fixture {
    fn new() -> Self {
        let (dir, db) = open_test_vault();
        let gate = VaultGate::new();
        let db = gate.vault_db(Arc::new(db)).unwrap();
        let device = db
            .read_blocking(|q| known_devices::list_devices(q))
            .unwrap()[0]
            .vault_device_uuid;
        Self {
            _dir: dir,
            _gate: gate,
            db,
            device,
            logs: tempfile::tempdir().unwrap(),
            base: "2026-11-21T07:02:02.000".parse().unwrap(),
        }
    }

    /// The Unix milliseconds of `offset` ms after the base moment.
    fn at(&self, offset: i64) -> i64 {
        self.base
            .to_zoned(TimeZone::system())
            .unwrap()
            .timestamp()
            .as_millisecond()
            + offset
    }

    fn now(&self) -> i64 {
        self.at(60_000)
    }

    fn folder(&self) -> Option<PathBuf> {
        Some(self.logs.path().to_path_buf())
    }

    fn write_log(&self, records: &[(i64, Level, &str)]) {
        let text: String = records
            .iter()
            .map(|(offset, level, message)| {
                let at = self.base + jiff::SignedDuration::from_millis(*offset);
                format!(
                    "{}\n",
                    format_record(at, *level, "haex_vault::import", message)
                )
            })
            .collect();
        std::fs::write(self.logs.path().join(FILE_NAME), text).unwrap();
    }

    async fn toast(&self, id: &str, offset: i64) {
        let (device, at) = (self.device, self.at(offset));
        let toast = MessageHistoryToast {
            id: id.to_owned(),
            kind: MessageHistoryKind::Error,
            title: id.to_owned(),
            description: None,
            origin: "Passwörter".to_owned(),
            first_at: at,
            last_at: at,
            repeats: 1,
        };
        self.db
            .write(move |tx| store::upsert(tx, device, &toast))
            .await
            .unwrap();
    }

    /// Extension entries at the given offsets, of this device unless `other` is set.
    async fn extension(&self, entries: Vec<(i64, &'static str)>, other: bool) {
        let device = if other { Uuid::new_v4() } else { self.device };
        let rows: Vec<_> = entries
            .into_iter()
            .map(|(offset, message)| (self.at(offset), message))
            .collect();
        self.db
            .write(move |tx| {
                tx.execute(
                    "INSERT OR IGNORE INTO dev_extensions_no_sync (id, public_key, name, \
                     display_name, vault_device_uuid, project_path, dev_url, installed_at, \
                     updated_at) VALUES (?1, 'key', 'notes', 'Notizen', ?2, '/p', 'http://x', 0, 0)",
                    params![EXT_ID, device.to_string()],
                )?;
                for (at, message) in rows {
                    tx.execute(
                        "INSERT INTO extension_logs_no_sync \
                         (extension_id, vault_device_uuid, level, message, created_at) \
                         VALUES (?1, ?2, 'error', ?3, ?4)",
                        params![EXT_ID, device.to_string(), message, at],
                    )?;
                }
                Ok(())
            })
            .await
            .unwrap();
    }

    async fn page(&self, query: MessageHistoryQuery) -> MessageHistoryPage {
        list(&self.db, self.device, self.folder(), query, self.now())
            .await
            .unwrap()
    }
}

fn query(limit: u32) -> MessageHistoryQuery {
    MessageHistoryQuery {
        limit,
        ..MessageHistoryQuery::default()
    }
}

fn titles(entries: &[MessageHistoryEntry]) -> Vec<(&str, &str)> {
    entries
        .iter()
        .map(|e| (e.source.as_str(), e.title.as_str()))
        .collect()
}

#[tokio::test]
async fn the_list_merges_toasts_log_lines_and_extension_entries_of_this_device() {
    let f = Fixture::new();
    f.toast("Import fehlgeschlagen", 0).await;
    f.write_log(&[
        (
            -800,
            Level::Warn,
            "legacy_haex_vault: a title is a blob\nrow 3",
        ),
        (-5_000, Level::Debug, "started"),
    ]);
    f.extension(vec![(500, "sync failed")], false).await;
    f.extension(vec![(600, "elsewhere")], true).await;

    let page = f.page(query(50)).await;
    assert!(page.log_readable);
    assert!(!page.more);
    assert_eq!(
        titles(&page.entries),
        vec![
            ("extension", "sync failed"),
            ("toast", "Import fehlgeschlagen"),
            ("log", "legacy_haex_vault: a title is a blob"),
            ("log", "started"),
        ]
    );
    let ext = &page.entries[0];
    assert_eq!(
        (ext.origin.as_str(), ext.kind),
        ("Notizen", MessageHistoryKind::Error)
    );
    let warn = &page.entries[2];
    assert_eq!(warn.kind, MessageHistoryKind::Warning);
    assert_eq!(warn.text.as_deref(), Some("row 3"));
    assert_eq!(warn.at, f.at(-800));
    assert_eq!(
        page.entries[3].kind,
        MessageHistoryKind::Info,
        "DEBUG is info"
    );
}

#[tokio::test]
async fn a_log_that_cannot_be_read_still_lists_the_toasts() {
    let f = Fixture::new();
    f.toast("kept", 0).await;
    let not_a_folder = f.logs.path().join("file");
    std::fs::write(&not_a_folder, "x").unwrap();
    let page = list(&f.db, f.device, Some(not_a_folder), query(50), f.now())
        .await
        .unwrap();
    assert!(!page.log_readable);
    assert_eq!(titles(&page.entries), vec![("toast", "kept")]);
}

#[tokio::test]
async fn the_sources_of_a_query_choose_what_is_read() {
    let f = Fixture::new();
    f.toast("t", 0).await;
    f.write_log(&[(1, Level::Error, "l")]);
    f.extension(vec![(2, "e")], false).await;
    for (source, title) in [
        (MessageHistorySource::Toast, "t"),
        (MessageHistorySource::Log, "l"),
        (MessageHistorySource::Extension, "e"),
    ] {
        let page = f
            .page(MessageHistoryQuery {
                sources: vec![source],
                ..query(50)
            })
            .await;
        assert_eq!(titles(&page.entries), vec![(source.as_str(), title)]);
    }
}

#[tokio::test]
async fn extension_entries_of_one_moment_page_across_reads_without_gaps() {
    let f = Fixture::new();
    f.extension((0..450).map(|_| (0, "same moment")).collect(), false)
        .await;
    f.toast("t", 0).await;
    let mut seen = HashSet::new();
    let mut page = f.page(query(200)).await;
    loop {
        for entry in &page.entries {
            assert!(seen.insert((entry.source, entry.key.clone())), "twice");
        }
        if !page.more {
            break;
        }
        page = f
            .page(MessageHistoryQuery {
                older_than: Some(page.entries.last().unwrap().cursor()),
                ..query(200)
            })
            .await;
    }
    assert_eq!(seen.len(), 451);

    let newer = f
        .page(MessageHistoryQuery {
            newer_than: Some(MessageHistoryCursor {
                at: f.at(0),
                source: String::new(),
                key: String::new(),
            }),
            ..query(200)
        })
        .await;
    assert_eq!(newer.entries.len(), 200);
    assert!(newer.more);
    assert!(newer.entries[0].key < newer.entries[1].key, "nearest first");
}

#[tokio::test]
async fn the_neighbours_come_from_every_source_within_ten_seconds() {
    let f = Fixture::new();
    f.toast("Import fehlgeschlagen", 0).await;
    f.toast("long before", -20_000).await;
    f.write_log(&[
        (-800, Level::Warn, "the cause"),
        (15_000, Level::Info, "long after"),
    ]);
    f.extension(vec![(3_000, "ext near")], false).await;
    let near = around(&f.db, f.device, f.folder(), f.at(0), None, f.now())
        .await
        .unwrap();
    assert_eq!(
        titles(&near),
        vec![
            ("log", "the cause"),
            ("toast", "Import fehlgeschlagen"),
            ("extension", "ext near"),
        ]
    );
}

#[tokio::test]
async fn the_neighbours_keep_the_nearest_extension_entries_beyond_the_read_cap() {
    let f = Fixture::new();
    f.extension(
        (0..600).map(|i| (-9_000 + 16 * i, "burst")).collect(),
        false,
    )
    .await;
    let at = f.at(-9_000);
    let anchor = (MessageHistorySource::Extension, merge::extension_key(1));
    let near = around(
        &f.db,
        f.device,
        f.folder(),
        at,
        Some(anchor.clone()),
        f.now(),
    )
    .await
    .unwrap();
    assert_eq!(near.len(), merge::AROUND_MAX);
    let keys: Vec<&str> = near.iter().map(|e| e.key.as_str()).collect();
    let nearest: Vec<String> = (1..=merge::AROUND_MAX as i64)
        .map(merge::extension_key)
        .collect();
    assert_eq!(
        keys,
        nearest.iter().map(String::as_str).collect::<Vec<_>>(),
        "the nearest entries, the anchor first"
    );
    assert_eq!(keys.first().copied(), Some(anchor.1.as_str()));
}

#[tokio::test]
async fn the_neighbour_query_includes_a_selected_extension_entry_beyond_both_reads() {
    let f = Fixture::new();
    f.extension((0..1_000).map(|_| (0, "burst")).collect(), false)
        .await;
    let anchor = (MessageHistorySource::Extension, merge::extension_key(500));
    let near = around(
        &f.db,
        f.device,
        f.folder(),
        f.at(0),
        Some(anchor.clone()),
        f.now(),
    )
    .await
    .unwrap();
    assert_eq!(near.len(), merge::AROUND_MAX);
    assert!(near
        .iter()
        .any(|entry| entry.source == anchor.0 && entry.key == anchor.1));
}

#[tokio::test]
async fn the_reach_is_the_oldest_time_of_each_source() {
    let f = Fixture::new();
    let empty = reach(&f.db, f.device, f.folder(), f.now()).await.unwrap();
    assert_eq!(empty, MessageHistoryReach::default());

    f.toast("a", -3_000).await;
    f.toast("b", 0).await;
    f.write_log(&[(-7_000, Level::Info, "x"), (0, Level::Info, "y")]);
    f.extension(vec![(-5_000, "e"), (0, "f")], false).await;
    let found = reach(&f.db, f.device, f.folder(), f.now()).await.unwrap();
    assert_eq!(
        found,
        MessageHistoryReach {
            toasts: Some(f.at(-3_000)),
            log: Some(f.at(-7_000)),
            extensions: Some(f.at(-5_000)),
        }
    );
    let unreadable = reach(
        &f.db,
        f.device,
        Some(Path::new("/dev/null").into()),
        f.now(),
    )
    .await
    .unwrap();
    assert_eq!(unreadable.log, None);
}

#[tokio::test]
async fn the_filters_of_a_query_reach_every_source() {
    let f = Fixture::new();
    f.toast("Import fehlgeschlagen", 0).await;
    f.toast("Gespeichert", 100).await;
    f.write_log(&[
        (-800, Level::Warn, "import slow"),
        (-700, Level::Error, "the IMPORT broke"),
    ]);
    f.extension(vec![(500, "import done?")], false).await;
    let page = f
        .page(MessageHistoryQuery {
            kinds: vec![MessageHistoryKind::Error],
            text: Some("Import".to_owned()),
            ..query(2)
        })
        .await;
    assert_eq!(
        titles(&page.entries),
        vec![
            ("extension", "import done?"),
            ("toast", "Import fehlgeschlagen")
        ]
    );
    assert!(page.more, "the error line of the log also matches");
}

#[tokio::test]
async fn a_ticket_is_drafted_from_the_entry_and_its_neighbours_without_personal_details() {
    let f = Fixture::new();
    f.toast("Import fehlgeschlagen", 0).await;
    f.write_log(&[(-800, Level::Warn, "could not read /home/anna/old.db")]);
    let values = ScrubValues {
        homes: vec!["/home/anna".to_owned()],
        user: Some("anna".to_owned()),
        hosts: Vec::new(),
    };
    let environment = Environment::of_device("standard");
    let entry = |key: &str| MessageHistoryEntryRef {
        source: MessageHistorySource::Toast,
        key: key.to_owned(),
        at: f.at(0),
    };
    let ticket = ticket_for(
        &f.db,
        f.device,
        f.folder(),
        entry("Import fehlgeschlagen"),
        &environment,
        &values,
        f.now(),
    )
    .await
    .unwrap();
    assert_eq!(ticket.title, "[error] Import fehlgeschlagen");
    assert!(
        ticket.body.contains("could not read ~/old.db"),
        "{}",
        ticket.body
    );
    assert!(!ticket.body.contains("anna"));

    let missing = ticket_for(
        &f.db,
        f.device,
        f.folder(),
        entry("gone"),
        &environment,
        &values,
        f.now(),
    )
    .await;
    assert!(
        matches!(missing, Err(HaexError::NotFound { .. })),
        "{missing:?}"
    );
}

#[path = "commands_measure_tests.rs"]
mod measure;
