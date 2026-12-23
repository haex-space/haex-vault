//! Reading the diagnostic log back into records (spec 117 research R5), for the message history.
//!
//! The reverse of [`super::sink::format_record`]: a line that starts with
//! `[YYYY-MM-DD][HH:MM:SS.mmm][LEVEL][origin] ` begins a record, every line after it that starts
//! with four spaces continues it (spec 098 `contracts/log-format.md`). A line that cannot be parsed
//! continues the record before it; first in a file it becomes a record of its own with level `INFO`
//! and origin `?`. The local time of a line becomes Unix milliseconds with the device's time zone at
//! reading.
//!
//! The key of a record is a hash of its raw text and a counter for equal records, not a file name and
//! offset: those change when the log rotates or is compacted, and the key must stay the same so a
//! cursor of the history stays valid. One edge cannot hold: when a compaction drops the earlier of
//! two identical records of the same millisecond and keeps the later, the survivor is read as the
//! first and loses its `#2`. The history merges by `(source, key)` and the survivor keeps its time,
//! so at worst a cursor on it is off by one entry.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use sha2::{Digest, Sha256};

use super::rotation::files_oldest_first;

const CONTINUATION: &str = "    ";
const UNKNOWN_ORIGIN: &str = "?";
const UNKNOWN_LEVEL: &str = "INFO";
/// Bytes of the hash kept in a key; 64 bits are plenty for the records of one log.
const KEY_BYTES: usize = 8;

/// One record of the diagnostic log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRecord {
    /// Unix milliseconds, from the local time of the line.
    pub at_ms: i64,
    /// The level as written: `ERROR`, `WARN`, `INFO`, `DEBUG` or `TRACE`.
    pub level: String,
    pub origin: String,
    /// The message with its continuation lines, the four spaces taken off.
    pub message: String,
    /// Stable across rotation and compaction; equal records get `#1`, `#2`, … in file order.
    pub key: String,
}

/// The records of one file's text, in order, keyed as if it were the whole log.
pub fn parse(text: &str) -> Vec<LogRecord> {
    let mut keys = Keys::default();
    parse_file(text)
        .into_iter()
        .map(|raw| raw.into_record(&mut keys))
        .collect()
}

/// Every record of the log in `folder`, the oldest first, after the queued records reached the file.
/// A missing folder or a file that vanished while reading (a rotation) is no error; a folder that
/// cannot be listed or read is.
pub fn read_folder(folder: &Path) -> io::Result<Vec<LogRecord>> {
    super::SINK.flush_sync();
    let mut keys = Keys::default();
    let mut records = Vec::new();
    for file in files_oldest_first(folder)? {
        let bytes = match fs::read(&file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let text = String::from_utf8_lossy(&bytes);
        records.extend(
            parse_file(&text)
                .into_iter()
                .map(|raw| raw.into_record(&mut keys)),
        );
    }
    Ok(records)
}

/// A record before its key: the raw text it was read from and its parts.
struct Raw {
    raw: String,
    at_ms: Option<i64>,
    level: String,
    origin: String,
    message: String,
}

impl Raw {
    fn into_record(self, keys: &mut Keys) -> LogRecord {
        LogRecord {
            key: keys.next(&self.raw),
            at_ms: self.at_ms.unwrap_or(0),
            level: self.level,
            origin: self.origin,
            message: self.message,
        }
    }
}

#[derive(Default)]
struct Keys {
    seen: HashMap<String, usize>,
}

impl Keys {
    fn next(&mut self, raw: &str) -> String {
        let digest = Sha256::digest(raw.as_bytes());
        let mut kept = [0; KEY_BYTES];
        kept.copy_from_slice(&digest[..KEY_BYTES]);
        let hash = format!("{:016x}", u64::from_be_bytes(kept));
        let count = self.seen.entry(hash.clone()).or_insert(0);
        *count += 1;
        if *count == 1 {
            hash
        } else {
            format!("{hash}#{count}")
        }
    }
}

fn parse_file(text: &str) -> Vec<Raw> {
    let mut records: Vec<Raw> = Vec::new();
    let zone = TimeZone::system();
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    for line in lines {
        if let Some(record) = header(line, &zone) {
            records.push(record);
            continue;
        }
        let Some(last) = records.last_mut() else {
            records.push(Raw {
                raw: line.to_owned(),
                at_ms: None,
                level: UNKNOWN_LEVEL.to_owned(),
                origin: UNKNOWN_ORIGIN.to_owned(),
                message: line.to_owned(),
            });
            continue;
        };
        last.raw.push('\n');
        last.raw.push_str(line);
        last.message.push('\n');
        last.message
            .push_str(line.strip_prefix(CONTINUATION).unwrap_or(line));
    }
    // A record of its own from an unparseable first line takes the time of the record after it.
    if records.first().is_some_and(|first| first.at_ms.is_none()) {
        records[0].at_ms = records.iter().find_map(|record| record.at_ms);
    }
    records
}

/// The parts of a line that begins a record, or `None`.
fn header(line: &str, zone: &TimeZone) -> Option<Raw> {
    // [2026-11-21][07:02:02.123][WARN][origin] message
    let rest = line.strip_prefix('[')?;
    let (date, rest) = rest.split_once("][")?;
    let (time, rest) = rest.split_once("][")?;
    let (level, rest) = rest.split_once("][")?;
    let (origin, message) = rest.split_once("] ")?;
    if !matches!(level, "ERROR" | "WARN" | "INFO" | "DEBUG" | "TRACE") {
        return None;
    }
    let at_ms = local_ms(date, time, zone)?;
    Some(Raw {
        raw: line.to_owned(),
        at_ms: Some(at_ms),
        level: level.to_owned(),
        origin: origin.to_owned(),
        message: message.to_owned(),
    })
}

fn local_ms(date: &str, time: &str, zone: &TimeZone) -> Option<i64> {
    if date.len() != 10 || time.len() != 12 {
        return None;
    }
    let at: DateTime = format!("{date}T{time}").parse().ok()?;
    let zoned = at.to_zoned(zone.clone()).ok()?;
    Some(zoned.timestamp().as_millisecond())
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
