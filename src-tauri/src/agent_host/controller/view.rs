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
    /// The whole of each shortened request fetched with `output`, by session and request id.
    whole_requests: BTreeMap<(String, String), Value>,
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
            whole_requests: BTreeMap::new(),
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

    /// The `basis` of an instruction written now (contracts/protocol.md, "Outdated
    /// instructions"): the last event of the session applied without a gap, 0 for one not seen.
    pub fn basis(&self, session: &str) -> u64 {
        self.last_applied(session)
    }

    /// Who answered a request, by its last `answered` event: a controller key, or `machine`. A
    /// later `answered` supersedes an earlier one (an answer at the machine overtook it).
    pub fn answered_by(&self, session: &str, request_id: &str) -> Option<&str> {
        self.events(session)
            .iter()
            .rev()
            .find(|event| event.kind == "answered" && event.body["requestId"] == request_id)
            .and_then(|event| event.body["by"].as_str())
    }

    /// The number of the last result applied without a gap before it.
    pub fn last_result(&self) -> u64 {
        self.control.last_applied()
    }

    /// The results applied so far, in order.
    pub fn results(&self) -> &[Item] {
        self.control.items()
    }

    /// The `request` event of a request of the session, if it was applied.
    pub fn request(&self, session: &str, request_id: &str) -> Option<&Item> {
        self.events(session)
            .iter()
            .find(|event| event.kind == "request" && event.body["requestId"] == request_id)
    }

    /// Keeps the whole of a shortened request, as reassembled from its output. It must be the
    /// request the event names; `false` when it is not.
    pub fn take_whole_request(&mut self, session: &str, whole: Value) -> bool {
        let Some(request_id) = whole["requestId"].as_str().map(str::to_owned) else {
            return false;
        };
        if self.request(session, &request_id).is_none() {
            return false;
        }
        self.whole_requests
            .insert((session.to_owned(), request_id), whole);
        true
    }

    /// The whole of a request: its event when nothing was cut, else the fetched output.
    pub fn whole_request(&self, session: &str, request_id: &str) -> Option<&Value> {
        let event = self.request(session, request_id)?;
        if event.body["truncated"] == true {
            self.whole_requests
                .get(&(session.to_owned(), request_id.to_owned()))
        } else {
            Some(&event.body)
        }
    }

    /// Whether the person can be offered to answer: the request is open, and the controller has
    /// all of it (spec, Session 2026-12-07; a shortened request needs its output first).
    pub fn answerable(&self, session: &str, request_id: &str) -> bool {
        let ended = self.events(session).iter().any(|event| {
            matches!(event.kind.as_str(), "answered" | "closed")
                && event.body["requestId"] == request_id
        });
        !ended && self.whole_request(session, request_id).is_some()
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
