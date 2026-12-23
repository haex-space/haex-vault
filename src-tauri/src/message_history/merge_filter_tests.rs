//! Tests of the filters of the list (spec 117 T030, US3): kinds and sources (none chosen is all),
//! a text found in title, text or origin without regard to case, all together, with paging.

use super::*;

fn filter(kinds: &[MessageHistoryKind], sources: &[MessageHistorySource], text: &str) -> Filter {
    Filter::new(kinds.to_vec(), sources.to_vec(), Some(text))
}

/// A page of the three sources through `filter`.
fn read_filtered(
    sources: &[Vec<MessageHistoryEntry>; 3],
    bound: &Bound,
    limit: usize,
    filter: &Filter,
) -> (Vec<MessageHistoryEntry>, bool) {
    let streams = sources
        .iter()
        .map(|entries| stream(entries.clone(), bound))
        .collect();
    page(streams, bound, limit, filter)
}

/// Every kind in every source: two toasts, a log line of each level, two extension entries.
fn varied() -> [Vec<MessageHistoryEntry>; 3] {
    let mut failed = toast("Speichern fehlgeschlagen", 6_000);
    failed.kind = MessageHistoryKind::Error;
    failed.text = Some("Die Datei ist gesperrt".to_owned());
    [
        vec![toast("Gespeichert", 1_000), failed],
        vec![
            log_entry(record(
                "l-err",
                2_000,
                "ERROR",
                "import failed\nblob in Title",
            )),
            log_entry(record("l-warn", 3_000, "WARN", "slow sync")),
            log_entry(record("l-debug", 4_000, "DEBUG", "started")),
        ],
        vec![
            extension_entry(ext_entry(1, 5_000, "error", "sync failed"), Some("Notizen")),
            extension_entry(ext_entry(2, 7_000, "info", "ready"), Some("Notizen")),
        ],
    ]
}

/// The keys of the page of `varied()` through the filter, newest first.
fn keys_through(filter: &Filter) -> Vec<String> {
    let (entries, more) = read_filtered(&varied(), &Bound::Newest, 50, filter);
    assert!(!more);
    entries.into_iter().map(|entry| entry.key).collect()
}

#[test]
fn the_kinds_narrow_the_list_and_none_chosen_is_all() {
    use MessageHistoryKind::*;
    let (ext1, ext2) = (extension_key(1), extension_key(2));
    assert_eq!(keys_through(&Filter::default()).len(), 7, "none chosen");
    assert_eq!(
        keys_through(&filter(&[Error], &[], "")),
        vec!["Speichern fehlgeschlagen", ext1.as_str(), "l-err"]
    );
    assert_eq!(
        keys_through(&filter(&[Warning, Success], &[], "")),
        vec!["l-warn", "Gespeichert"]
    );
    assert_eq!(
        keys_through(&filter(&[Info], &[], "")),
        vec![ext2.as_str(), "l-debug"],
        "a DEBUG line counts as information"
    );
}

#[test]
fn the_sources_narrow_the_list_and_none_chosen_is_all() {
    use MessageHistorySource::*;
    let (ext1, ext2) = (extension_key(1), extension_key(2));
    assert_eq!(
        keys_through(&filter(&[], &[Toast], "")),
        vec!["Speichern fehlgeschlagen", "Gespeichert"]
    );
    assert_eq!(
        keys_through(&filter(&[], &[Log, Extension], "")),
        vec![ext2.as_str(), ext1.as_str(), "l-debug", "l-warn", "l-err"]
    );
    let all = filter(&[], &[], "");
    assert!([Toast, Log, Extension]
        .iter()
        .all(|source| all.wants(*source)));
    assert!(!filter(&[], &[Log], "").wants(Toast));
}

#[test]
fn the_text_is_found_in_title_text_or_origin_without_regard_to_case() {
    let (ext1, ext2) = (extension_key(1), extension_key(2));
    assert_eq!(
        keys_through(&filter(&[], &[], "GESPERRT")),
        vec!["Speichern fehlgeschlagen"],
        "in the text of a toast"
    );
    assert_eq!(
        keys_through(&filter(&[], &[], "title")),
        vec!["l-err"],
        "in the text of a log line"
    );
    assert_eq!(
        keys_through(&filter(&[], &[], "notiz")),
        vec![ext2.as_str(), ext1.as_str()],
        "in the origin"
    );
    assert_eq!(
        keys_through(&filter(&[], &[], "Sync")),
        vec![ext1.as_str(), "l-warn"],
        "in a title"
    );
    assert_eq!(
        keys_through(&filter(&[], &[], "  ")).len(),
        7,
        "blank is no filter"
    );
    assert!(keys_through(&filter(&[], &[], "nirgends")).is_empty());
}

#[test]
fn the_text_search_uses_unicode_case_folding() {
    let mut entry = toast("ΟΣ", 1_000);
    entry.kind = MessageHistoryKind::Info;
    assert!(filter(&[], &[], "Σ").matches(&entry));
    assert!(filter(&[], &[], "SS").matches(&toast("Straße", 1_000)));
}

#[test]
fn the_filters_combine_and_page_without_gaps_in_both_directions() {
    let kinds = [
        MessageHistoryKind::Error,
        MessageHistoryKind::Warning,
        MessageHistoryKind::Success,
    ];
    let words = ["upload failed", "saved", "Upload FAILED twice"];
    let sources: [Vec<MessageHistoryEntry>; 3] = [
        (0..40)
            .map(|i| {
                let mut entry = toast(&format!("t{i:02} {}", words[i % 3]), 1_000 + i as i64 * 7);
                entry.kind = kinds[i % 3];
                entry
            })
            .collect(),
        (0..40)
            .map(|i| {
                let level = ["ERROR", "WARN", "INFO"][i % 3];
                let message = format!("l{i:02} {}", words[i % 3]);
                log_entry(record(
                    &format!("l{i:02}"),
                    1_003 + i as i64 * 5,
                    level,
                    &message,
                ))
            })
            .collect(),
        (0..40)
            .map(|i| {
                let level = ["error", "info"][i % 2];
                let message = format!("e{i:02} {}", words[i % 3]);
                extension_entry(
                    ext_entry(i as i64 + 1, 1_001 + i as i64 * 3, level, &message),
                    None,
                )
            })
            .collect(),
    ];
    let wanted = filter(
        &[MessageHistoryKind::Error],
        &[MessageHistorySource::Toast, MessageHistorySource::Extension],
        "upload failed",
    );
    let (all, _) = read(&sources, &Bound::Newest, 1_000);
    let expected: Vec<_> = all
        .iter()
        .filter(|entry| {
            entry.kind == MessageHistoryKind::Error
                && entry.source != MessageHistorySource::Log
                && entry.title.to_lowercase().contains("upload failed")
        })
        .cloned()
        .collect();
    assert!(expected.len() > 6, "the test needs several pages");

    let mut paged = Vec::new();
    let (mut entries, mut more) = read_filtered(&sources, &Bound::Newest, 3, &wanted);
    loop {
        assert!(
            entries.len() == 3 || !more,
            "a page is full while more remain"
        );
        paged.extend(entries.iter().cloned());
        if !more {
            break;
        }
        let cursor = entries.last().unwrap().cursor();
        (entries, more) = read_filtered(&sources, &Bound::OlderThan(cursor), 3, &wanted);
    }
    assert_eq!(ids(&paged), ids(&expected));

    let mut newer = Vec::new();
    let mut cursor = MessageHistoryCursor {
        at: 0,
        source: String::new(),
        key: String::new(),
    };
    loop {
        let (entries, more) = read_filtered(&sources, &Bound::NewerThan(cursor), 3, &wanted);
        newer.extend(entries.iter().cloned());
        if !more {
            break;
        }
        cursor = entries.last().unwrap().cursor();
    }
    newer.reverse();
    assert_eq!(
        ids(&newer),
        ids(&expected),
        "nearest first, the same entries"
    );
}

#[test]
fn the_comparison_in_place_finds_what_the_folded_copy_finds() {
    let fields = [
        "",
        "a",
        "Read Page 12 of the ACCOUNT",
        "aaab",
        "Straße",
        "ÄRGER im Log",
        "\u{212a}elvin",
        "[x]@{y}",
    ];
    let texts = [
        "",
        "a",
        "AAB",
        "account",
        "page 12 of",
        "ss",
        "ß",
        "ärger",
        "k",
        "\u{212a}",
        "[X]",
        "{x}",
        "`",
        "longer than every one of the fields above",
    ];
    for field in fields {
        for text in texts {
            let folded: String = text.case_fold().collect();
            let copy: String = field.case_fold().collect();
            assert_eq!(
                contains_folded(field, &folded),
                copy.contains(&folded),
                "{text:?} in {field:?}"
            );
        }
    }
}
