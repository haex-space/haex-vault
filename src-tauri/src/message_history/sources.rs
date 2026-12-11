//! Reading the sources of the history where they are kept (spec 117 research R6, FR-004): the
//! records of the diagnostic log in the vault's folder, and the extension log entries of this device
//! as a stream in the order of a page. The kept toasts are read by [`super::store`].

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use uuid::Uuid;

use super::merge;
use super::store::Bound;
use super::types::MessageHistoryEntry;
use crate::diagnostic_log::lines::{self, LogRecord};
use crate::extensions::logs::{self, LogEntry};
use crate::storage::query::Query;

/// Extension entries read in one go.
const CHUNK: i64 = 200;

/// The records of the log in `folder`, oldest first; `None` when the log cannot be read (FR-014).
/// No folder (no vault name) is an empty log. A failure is not logged: the line would announce
/// itself to the open page, which would read the log again.
pub(crate) async fn read_log(folder: Option<PathBuf>) -> Option<Vec<LogRecord>> {
    let Some(folder) = folder else {
        return Some(Vec::new());
    };
    tokio::task::spawn_blocking(move || lines::read_folder(&folder))
        .await
        .ok()?
        .ok()
}

/// The time of the oldest record of a log; records without a time of their own (0) do not count.
pub(crate) fn oldest_record(records: &[LogRecord]) -> Option<i64> {
    records
        .iter()
        .map(|record| record.at_ms)
        .filter(|at| *at > 0)
        .min()
}

/// The extension entries of this device beyond a page's bound, in the order of the page, read in
/// chunks while the merge asks for more. A failed read ends the stream and is kept in `error`.
pub(crate) struct ExtensionStream<'a, Q: Query> {
    q: &'a mut Q,
    device: Uuid,
    from: (i64, i64),
    newest_first: bool,
    names: &'a HashMap<String, String>,
    buffer: VecDeque<LogEntry>,
    done: bool,
    error: &'a mut Option<haex_crdt::Error>,
}

impl<'a, Q: Query> ExtensionStream<'a, Q> {
    /// Starts at the cursor's time, every entry of that time included; the merge skips those before
    /// the cursor itself.
    pub(crate) fn new(
        q: &'a mut Q,
        device: Uuid,
        bound: &Bound,
        names: &'a HashMap<String, String>,
        error: &'a mut Option<haex_crdt::Error>,
    ) -> Self {
        let (from, newest_first) = match bound {
            Bound::Newest => ((i64::MAX, i64::MAX), true),
            Bound::OlderThan(cursor) => ((cursor.at, i64::MAX), true),
            Bound::NewerThan(cursor) => ((cursor.at, i64::MIN), false),
        };
        Self {
            q,
            device,
            from,
            newest_first,
            names,
            buffer: VecDeque::new(),
            done: false,
            error,
        }
    }

    fn fill(&mut self) {
        match logs::read_beyond(self.q, self.device, self.from, self.newest_first, CHUNK) {
            Ok(entries) => {
                self.done = (entries.len() as i64) < CHUNK;
                if let Some(last) = entries.last() {
                    self.from = (last.created_at, last.id);
                }
                self.buffer.extend(entries);
            }
            Err(error) => {
                *self.error = Some(error);
                self.done = true;
            }
        }
    }
}

impl<Q: Query> Iterator for ExtensionStream<'_, Q> {
    type Item = MessageHistoryEntry;

    fn next(&mut self) -> Option<MessageHistoryEntry> {
        if self.buffer.is_empty() && !self.done {
            self.fill();
        }
        let entry = self.buffer.pop_front()?;
        let name = self.names.get(&entry.extension_id).map(String::as_str);
        Some(merge::extension_entry(entry, name))
    }
}
