//! Tests of merging the three sources into one list (spec 117 T024, research R6, R7, R8).

use super::*;
use crate::message_history::types::MessageHistoryCursor;

fn toast(key: &str, at: i64) -> MessageHistoryEntry {
    MessageHistoryEntry {
        source: MessageHistorySource::Toast,
        key: key.to_owned(),
        at,
        first_at: Some(at),
        kind: MessageHistoryKind::Success,
        level: None,
        origin: "Einstellungen".to_owned(),
        title: key.to_owned(),
        text: None,
        repeats: Some(1),
    }
}

fn record(key: &str, at: i64, level: &str, message: &str) -> LogRecord {
    LogRecord {
        at_ms: at,
        level: level.to_owned(),
        origin: "haex_vault::import".to_owned(),
        message: message.to_owned(),
        key: key.to_owned(),
    }
}

fn line(key: &str, at: i64) -> MessageHistoryEntry {
    log_entry(record(key, at, "WARN", key))
}

fn ext_entry(id: i64, at: i64, level: &str, message: &str) -> LogEntry {
    LogEntry {
        id,
        extension_id: "ext-1".to_owned(),
        level: level.to_owned(),
        message: message.to_owned(),
        metadata: None,
        created_at: at,
    }
}

fn ext(id: i64, at: i64) -> MessageHistoryEntry {
    extension_entry(ext_entry(id, at, "error", "failed"), Some("Notizen"))
}

fn stream<'a>(
    entries: Vec<MessageHistoryEntry>,
    bound: &Bound,
) -> Box<dyn Iterator<Item = MessageHistoryEntry> + 'a> {
    Box::new(ordered(entries, bound).into_iter())
}

/// A page of the three sources, each given whole.
fn read(
    sources: &[Vec<MessageHistoryEntry>; 3],
    bound: &Bound,
    limit: usize,
) -> (Vec<MessageHistoryEntry>, bool) {
    let streams = sources
        .iter()
        .map(|entries| stream(entries.clone(), bound))
        .collect();
    page(streams, bound, limit, &Filter::default())
}

fn ids(entries: &[MessageHistoryEntry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| format!("{}:{}@{}", e.source.as_str(), e.key, e.at))
        .collect()
}

fn mixed() -> [Vec<MessageHistoryEntry>; 3] {
    [
        vec![toast("t1", 1_000), toast("t2", 3_000), toast("t3", 3_000)],
        vec![line("l1", 2_000), line("l2", 3_000), line("l3", 5_000)],
        vec![ext(1, 3_000), ext(2, 4_000), ext(10, 3_000)],
    ]
}

#[test]
fn three_sources_merge_by_time_then_source_then_key() {
    let (entries, more) = read(&mixed(), &Bound::Newest, 50);
    assert!(!more);
    let ext1 = extension_key(1);
    let ext10 = extension_key(10);
    assert_eq!(
        ids(&entries),
        vec![
            "log:l3@5000".to_owned(),
            format!("extension:{}@4000", extension_key(2)),
            "toast:t3@3000".to_owned(),
            "toast:t2@3000".to_owned(),
            "log:l2@3000".to_owned(),
            format!("extension:{ext10}@3000"),
            format!("extension:{ext1}@3000"),
            "log:l1@2000".to_owned(),
            "toast:t1@1000".to_owned(),
        ]
    );
}

#[test]
fn the_older_cursor_pages_without_gaps_or_doubles() {
    let sources = mixed();
    let (all, _) = read(&sources, &Bound::Newest, 50);
    let mut paged = Vec::new();
    let (mut entries, mut more) = read(&sources, &Bound::Newest, 2);
    loop {
        paged.extend(entries.iter().cloned());
        if !more {
            break;
        }
        let cursor = entries.last().unwrap().cursor();
        (entries, more) = read(&sources, &Bound::OlderThan(cursor), 2);
    }
    assert_eq!(ids(&paged), ids(&all));
}

#[test]
fn a_newer_read_of_450_entries_comes_in_chunks_of_200_nearest_first() {
    let sources = [
        (0..150)
            .map(|i| toast(&format!("t{i:03}"), 10_000 + i))
            .collect(),
        (0..150)
            .map(|i| line(&format!("l{i:03}"), 10_000 + i))
            .collect(),
        (0..150).map(|i| ext(i + 1, 10_000 + i)).collect(),
    ];
    let mut cursor = MessageHistoryCursor {
        at: 9_999,
        source: String::new(),
        key: String::new(),
    };
    let mut sizes = Vec::new();
    let mut found = Vec::new();
    loop {
        let (entries, more) = read(&sources, &Bound::NewerThan(cursor.clone()), 200);
        sizes.push((entries.len(), more));
        assert!(
            entries
                .windows(2)
                .all(|pair| newest_first(&pair[1], &pair[0]).is_lt()),
            "nearest first"
        );
        found.extend(entries.iter().cloned());
        if !more {
            break;
        }
        cursor = entries.last().unwrap().cursor();
    }
    assert_eq!(sizes, vec![(200, true), (200, true), (50, false)]);
    let unique: HashSet<_> = found.iter().map(|e| (e.source, e.key.clone())).collect();
    assert_eq!(unique.len(), 450, "none missing, none twice");
}

#[test]
fn the_overlapping_cursor_returns_a_late_entry_and_a_key_read_twice_is_taken_once() {
    // The page holds everything up to 50 000; a log line timed 49 000 reached the file later.
    let newest = toast("t-new", 50_000);
    let late = line("l-late", 49_000);
    let overlap = MessageHistoryCursor {
        at: newest.at - 30_000,
        source: String::new(),
        key: String::new(),
    };
    let sources = [vec![newest.clone(), newest.clone()], vec![late], vec![]];
    let (entries, more) = read(&sources, &Bound::NewerThan(overlap), 200);
    assert!(!more);
    assert_eq!(ids(&entries), vec!["log:l-late@49000", "toast:t-new@50000"]);
}

#[test]
fn levels_map_to_kinds_and_only_toasts_are_success() {
    for (level, kind) in [
        ("ERROR", MessageHistoryKind::Error),
        ("WARN", MessageHistoryKind::Warning),
        ("INFO", MessageHistoryKind::Info),
        ("DEBUG", MessageHistoryKind::Info),
        ("TRACE", MessageHistoryKind::Info),
    ] {
        assert_eq!(log_entry(record("k", 1, level, "m")).kind, kind, "{level}");
    }
    for (level, kind) in [
        ("error", MessageHistoryKind::Error),
        ("warn", MessageHistoryKind::Warning),
        ("info", MessageHistoryKind::Info),
        ("debug", MessageHistoryKind::Info),
    ] {
        let entry = extension_entry(ext_entry(1, 1, level, "m"), None);
        assert_eq!(entry.kind, kind, "{level}");
        assert_eq!(entry.level.as_deref(), Some(level));
    }
}

#[test]
fn a_log_record_splits_into_title_and_text() {
    let entry = log_entry(record(
        "k",
        7,
        "WARN",
        "legacy_haex_vault: could not read a title\nError: blob in title\n  at row 3",
    ));
    assert_eq!(entry.source, MessageHistorySource::Log);
    assert_eq!(entry.title, "legacy_haex_vault: could not read a title");
    assert_eq!(
        entry.text.as_deref(),
        Some("Error: blob in title\n  at row 3")
    );
    assert_eq!(entry.origin, "haex_vault::import");
    assert_eq!(entry.level.as_deref(), Some("WARN"));
    assert_eq!((entry.first_at, entry.repeats), (None, None));

    let single = log_entry(record("k", 7, "INFO", "one line"));
    assert_eq!((single.title.as_str(), single.text), ("one line", None));
}

#[test]
fn an_extension_entry_carries_its_name_its_text_and_its_metadata() {
    let mut raw = ext_entry(42, 9, "error", "sync failed\nstatus 500");
    raw.metadata = Some(r#"{"url":"x"}"#.to_owned());
    let entry = extension_entry(raw.clone(), Some("Notizen"));
    assert_eq!(entry.origin, "Notizen");
    assert_eq!(entry.key, extension_key(42));
    assert_eq!(entry.title, "sync failed");
    assert_eq!(entry.text.as_deref(), Some("status 500\n\n{\"url\":\"x\"}"));

    let unnamed = extension_entry(raw, None);
    assert_eq!(
        unnamed.origin, "ext-1",
        "the id stands in for a missing name"
    );
}

#[test]
fn the_anchor_stays_among_the_nearest_when_its_tie_ranks_beyond_the_cut() {
    let at = 100_000;
    let crowd: Vec<_> = (0..300).map(|i| line(&format!("c{i:03}"), at)).collect();
    let anchor = (MessageHistorySource::Log, "c000".to_owned());
    let without = around(at, None, crowd.clone());
    assert!(
        !without
            .iter()
            .any(|e| e.source == anchor.0 && e.key == anchor.1),
        "without the anchor it ranks beyond the cut"
    );

    let near = around(at, Some(anchor.clone()), crowd);
    assert_eq!(near.len(), AROUND_MAX);
    assert!(
        near.iter()
            .any(|e| e.source == anchor.0 && e.key == anchor.1),
        "the anchor is kept"
    );
    assert!(near.windows(2).all(|p| p[0].at <= p[1].at), "oldest first");
}

#[test]
fn neighbours_are_every_source_within_ten_seconds_at_most_100_oldest_first() {
    let at = 100_000;
    let mut entries = vec![
        toast("before-window", at - AROUND_MS - 1),
        toast("t", at),
        line("cause", at - 800),
        ext(7, at + 2_000),
        line("after-window", at + AROUND_MS + 1),
        line("edge", at + AROUND_MS),
    ];
    entries.push(entries[1].clone());
    let near = around(at, None, entries);
    assert_eq!(
        ids(&near),
        vec![
            "log:cause@99200".to_owned(),
            "toast:t@100000".to_owned(),
            format!("extension:{}@102000", extension_key(7)),
            "log:edge@110000".to_owned(),
        ]
    );

    let crowd: Vec<_> = (0..300)
        .map(|i| line(&format!("c{i:03}"), at - 150 + i))
        .collect();
    let near = around(at, None, crowd);
    assert_eq!(near.len(), AROUND_MAX);
    assert!(near.iter().all(|e| (e.at - at).abs() <= 50), "the nearest");
    assert!(near.windows(2).all(|p| p[0].at <= p[1].at), "oldest first");
}

#[path = "merge_filter_tests.rs"]
mod filters;
