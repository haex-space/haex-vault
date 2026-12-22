//! One list from three sources (spec 117 research R6, R8): the kept toasts, the records of the
//! diagnostic log and the entries of the extension logs, merged into the order of the page.
//!
//! Pure: every source comes in as an iterator already in the order of the page, and nothing here
//! touches a database or a file. The order is `(at, source, key)`, the greater first; a page after a
//! `newerThan` cursor runs the other way, nearest first (`contracts/commands.md`). The filters of a
//! query apply before the limit, so a page is full while more entries match (user story 3).

use std::cmp::Ordering;
use std::collections::HashSet;
use std::iter::Peekable;
use unicode_casefold::UnicodeCaseFold;

use super::store::Bound;
use super::types::{
    MessageHistoryCursor, MessageHistoryEntry, MessageHistoryKind, MessageHistoryQuery,
    MessageHistorySource,
};
use crate::diagnostic_log::lines::LogRecord;
use crate::extensions::logs::LogEntry;

/// How far before and after an entry its neighbours reach (research R8).
pub const AROUND_MS: i64 = 10_000;
/// The most neighbours of an entry.
pub const AROUND_MAX: usize = 100;

/// The filters of a query (spec 117 US3): kinds and sources, none chosen meaning all, and a text
/// that the title, the text or the origin contains without regard to case; a blank text is none.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    kinds: Vec<MessageHistoryKind>,
    sources: Vec<MessageHistorySource>,
    /// Unicode case-folded search text.
    text: Option<String>,
}

impl Filter {
    pub fn new(
        kinds: Vec<MessageHistoryKind>,
        sources: Vec<MessageHistorySource>,
        text: Option<&str>,
    ) -> Self {
        let text = text
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(|text| text.case_fold().collect());
        Self {
            kinds,
            sources,
            text,
        }
    }

    /// The filters of `query`.
    pub fn of(query: &MessageHistoryQuery) -> Self {
        Self::new(
            query.kinds.clone(),
            query.sources.clone(),
            query.text.as_deref(),
        )
    }

    /// Whether entries of `source` can pass: a source that cannot is not read at all.
    pub fn wants(&self, source: MessageHistorySource) -> bool {
        self.sources.is_empty() || self.sources.contains(&source)
    }

    /// Whether `entry` passes every filter.
    pub fn matches(&self, entry: &MessageHistoryEntry) -> bool {
        self.wants(entry.source)
            && (self.kinds.is_empty() || self.kinds.contains(&entry.kind))
            && self.text.as_deref().is_none_or(|text| {
                [Some(&entry.title), entry.text.as_ref(), Some(&entry.origin)]
                    .into_iter()
                    .flatten()
                    .any(|field| contains_folded(field, text))
            })
    }
}

/// Whether `field` contains `folded`, a case-folded text, without regard to case. ASCII folds to
/// ASCII, one byte for one, so an ASCII field is compared in place: a search reads every line of the
/// log, and a folded copy of each took most of its time (research R5).
fn contains_folded(field: &str, folded: &str) -> bool {
    if !field.is_ascii() {
        return field.case_fold().collect::<String>().contains(folded);
    }
    let (field, folded) = (field.as_bytes(), folded.as_bytes());
    let Some(first) = folded.first() else {
        return true;
    };
    field.windows(folded.len()).any(|window| {
        window[0].to_ascii_lowercase() == *first && window.eq_ignore_ascii_case(folded)
    })
}

/// The kind of a log or extension level: `ERROR` → error, `WARN` → warning, the rest → info. Only
/// toasts are success (research R6).
pub fn kind_of_level(level: &str) -> MessageHistoryKind {
    if level.eq_ignore_ascii_case("error") {
        MessageHistoryKind::Error
    } else if level.eq_ignore_ascii_case("warn") || level.eq_ignore_ascii_case("warning") {
        MessageHistoryKind::Warning
    } else {
        MessageHistoryKind::Info
    }
}

/// The entry of a log record: its first line is the title, the rest the text.
pub fn log_entry(record: LogRecord) -> MessageHistoryEntry {
    let (title, text) = split(&record.message);
    MessageHistoryEntry {
        source: MessageHistorySource::Log,
        key: record.key,
        at: record.at_ms,
        first_at: None,
        kind: kind_of_level(&record.level),
        level: Some(record.level),
        origin: record.origin,
        title,
        text,
        repeats: None,
    }
}

/// The entry of an extension log entry, with the extension's name as its origin (its id when it has
/// none). The metadata follows the text.
pub fn extension_entry(entry: LogEntry, name: Option<&str>) -> MessageHistoryEntry {
    let (title, rest) = split(&entry.message);
    let text = match (rest, entry.metadata) {
        (Some(rest), Some(metadata)) => Some(format!("{rest}\n\n{metadata}")),
        (rest, metadata) => rest.or(metadata),
    };
    MessageHistoryEntry {
        source: MessageHistorySource::Extension,
        key: extension_key(entry.id),
        at: entry.created_at,
        first_at: None,
        kind: kind_of_level(&entry.level),
        level: Some(entry.level),
        origin: name
            .filter(|name| !name.is_empty())
            .map_or(entry.extension_id, str::to_owned),
        title,
        text,
        repeats: None,
    }
}

/// The key of an extension entry: its id, with leading zeros so the keys order like the ids.
pub fn extension_key(id: i64) -> String {
    format!("{id:020}")
}

/// The first line, and the lines after it when there are any.
fn split(message: &str) -> (String, Option<String>) {
    match message.split_once('\n') {
        Some((first, rest)) if !rest.trim().is_empty() => (first.to_owned(), Some(rest.to_owned())),
        Some((first, _)) => (first.to_owned(), None),
        None => (message.to_owned(), None),
    }
}

/// The position of an entry in the order of the list.
fn position(entry: &MessageHistoryEntry) -> (i64, &str, &str) {
    (entry.at, entry.source.as_str(), entry.key.as_str())
}

fn cursor_position(cursor: &MessageHistoryCursor) -> (i64, &str, &str) {
    (cursor.at, cursor.source.as_str(), cursor.key.as_str())
}

/// Orders like the list: the greater `(at, source, key)` first.
pub fn newest_first(a: &MessageHistoryEntry, b: &MessageHistoryEntry) -> Ordering {
    position(b).cmp(&position(a))
}

/// Whether `entry` lies beyond the start of a page at `bound`.
pub fn admits(bound: &Bound, entry: &MessageHistoryEntry) -> bool {
    match bound {
        Bound::Newest => true,
        Bound::OlderThan(cursor) => position(entry) < cursor_position(cursor),
        Bound::NewerThan(cursor) => position(entry) > cursor_position(cursor),
    }
}

/// The order of a page at `bound`: newest first, or nearest first after a `newerThan` cursor.
pub fn page_order(bound: &Bound, a: &MessageHistoryEntry, b: &MessageHistoryEntry) -> Ordering {
    match bound {
        Bound::NewerThan(_) => newest_first(b, a),
        _ => newest_first(a, b),
    }
}

/// The entries of `entries` beyond `bound`, in the order of its page: the stream of a source that is
/// read whole (the log).
pub fn ordered(
    entries: impl IntoIterator<Item = MessageHistoryEntry>,
    bound: &Bound,
) -> Vec<MessageHistoryEntry> {
    let mut entries: Vec<_> = entries
        .into_iter()
        .filter(|entry| admits(bound, entry))
        .collect();
    entries.sort_by(|a, b| page_order(bound, a, b));
    entries
}

/// A page of at most `limit` entries from `streams` that pass `filter`, each stream already in the
/// order of the page at `bound`, and whether more remain. An entry before the bound is skipped, and
/// an entry of a `(source, key)` already taken is taken once.
pub fn page<'a>(
    streams: Vec<Box<dyn Iterator<Item = MessageHistoryEntry> + 'a>>,
    bound: &Bound,
    limit: usize,
    filter: &Filter,
) -> (Vec<MessageHistoryEntry>, bool) {
    let mut streams: Vec<Peekable<_>> = streams
        .into_iter()
        .map(|stream| {
            stream
                .filter(|entry| admits(bound, entry) && filter.matches(entry))
                .peekable()
        })
        .collect();
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    while entries.len() <= limit {
        let next = streams
            .iter_mut()
            .enumerate()
            .filter_map(|(index, stream)| stream.peek().map(|entry| (index, entry)))
            .min_by(|(_, a), (_, b)| page_order(bound, a, b))
            .map(|(index, _)| index);
        let Some(index) = next else {
            break;
        };
        let Some(entry) = streams[index].next() else {
            break;
        };
        if seen.insert((entry.source, entry.key.clone())) {
            entries.push(entry);
        }
    }
    let more = entries.len() > limit;
    entries.truncate(limit);
    (entries, more)
}

/// The neighbours of the moment `at`: the entries from `AROUND_MS` before to `AROUND_MS` after it,
/// the `AROUND_MAX` nearest, oldest first (research R8).
pub fn around(
    at: i64,
    anchor: Option<(MessageHistorySource, String)>,
    entries: impl IntoIterator<Item = MessageHistoryEntry>,
) -> Vec<MessageHistoryEntry> {
    let mut seen = HashSet::new();
    let mut near: Vec<_> = entries
        .into_iter()
        .filter(|entry| (entry.at - at).abs() <= AROUND_MS)
        .filter(|entry| seen.insert((entry.source, entry.key.clone())))
        .collect();
    near.sort_by(|a, b| {
        (a.at - at)
            .abs()
            .cmp(&(b.at - at).abs())
            .then_with(|| newest_first(a, b))
    });
    let cut = anchor.and_then(|(source, key)| {
        near.iter()
            .position(|entry| entry.source == source && entry.key == key)
            .filter(|index| *index >= AROUND_MAX)
            .map(|index| near[index].clone())
    });
    near.truncate(AROUND_MAX);
    if let Some(entry) = cut {
        near.pop();
        near.push(entry);
    }
    near.sort_by(|a, b| newest_first(b, a));
    near
}

#[cfg(test)]
#[path = "merge_tests.rs"]
mod tests;
