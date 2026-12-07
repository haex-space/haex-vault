//! The controller's view of a host (data-model.md, "Controller view"): per session the events
//! applied so far, in order and without a gap, and for the control stream the results. Memory only.
//! A gap is not an error: `apply` names it, and the caller asks the host for the missing range
//! (`history` for a session, `resultHistory` for the control stream).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::agent_host::protocol::sequence::{Arrival, Mode, Tracker};

/// How many items ahead of a gap a view keeps. An item that does not fit is dropped, and the
/// repair of the gap brings it again.
pub const BUFFER_ITEMS: usize = 256;

/// What the arrival of one numbered item did to a view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Apply {
    /// The item, and any buffered ones that follow it, joined the list.
    Applied,
    /// Already applied or already buffered.
    Duplicate,
    /// Ahead of a gap: ask for the numbers `from` to `to`, inclusive.
    Gap { from: u64, to: u64 },
}

impl From<&Arrival<Item>> for Apply {
    fn from(arrival: &Arrival<Item>) -> Self {
        match arrival {
            Arrival::Applied(_) => Self::Applied,
            Arrival::Duplicate => Self::Duplicate,
            Arrival::Gap { from, to } => Self::Gap {
                from: *from,
                to: *to,
            },
        }
    }
}

/// One numbered item of a stream: an event of a session or a result on the control stream.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub seq: u64,
    /// The `type` of an event, or of the command a result answers.
    pub kind: String,
    pub body: Value,
}

/// The items of one strict stream, applied in order.
pub struct StreamView {
    tracker: Tracker<Item>,
    applied: Vec<Item>,
}

impl StreamView {
    pub fn new(buffer: usize) -> Self {
        Self {
            tracker: Tracker::new(Mode::Strict, buffer),
            applied: Vec::new(),
        }
    }

    pub fn apply(&mut self, item: Item) -> Apply {
        let seq = item.seq;
        let arrival = self.tracker.apply(seq, item);
        let result = Apply::from(&arrival);
        if let Arrival::Applied(ready) = arrival {
            self.applied.extend(ready);
        }
        result
    }

    /// The items applied so far, in order.
    pub fn items(&self) -> &[Item] {
        &self.applied
    }

    /// The number of the last item applied, 0 when there is none; every number up to it was seen.
    pub fn last_applied(&self) -> u64 {
        self.tracker.next_expected() - 1
    }
}

/// What a controller holds of one host.
pub struct View {
    buffer: usize,
    sessions: BTreeMap<String, StreamView>,
    control: StreamView,
}

impl Default for View {
    fn default() -> Self {
        Self::new(BUFFER_ITEMS)
    }
}

impl View {
    pub fn new(buffer: usize) -> Self {
        Self {
            buffer,
            sessions: BTreeMap::new(),
            control: StreamView::new(buffer),
        }
    }

    /// An event of `session`, by its own number.
    pub fn apply_event(&mut self, session: &str, event: Item) -> Apply {
        let buffer = self.buffer;
        self.sessions
            .entry(session.to_owned())
            .or_insert_with(|| StreamView::new(buffer))
            .apply(event)
    }

    /// A result on the control stream, by its number there.
    pub fn apply_result(&mut self, result: Item) -> Apply {
        self.control.apply(result)
    }

    /// The events of a session applied so far; empty for a session not seen.
    pub fn events(&self, session: &str) -> &[Item] {
        self.sessions
            .get(session)
            .map_or(&[], |stream| stream.items())
    }

    /// The number of the last event applied for the session, 0 for one not seen.
    pub fn last_applied(&self, session: &str) -> u64 {
        self.sessions
            .get(session)
            .map_or(0, StreamView::last_applied)
    }

    /// The number of the last result applied without a gap before it.
    pub fn last_result(&self) -> u64 {
        self.control.last_applied()
    }

    /// The results applied so far, in order.
    pub fn results(&self) -> &[Item] {
        self.control.items()
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
