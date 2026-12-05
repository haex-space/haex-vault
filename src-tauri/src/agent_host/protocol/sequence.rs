//! Sequence numbers per stream: in order and gap-free for events, tolerant for commands
//! (contracts/protocol.md, "Streams and numbering"; research R7).

use std::collections::BTreeMap;

/// What a stream does with a gap: a fault to repair, or normal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Events and results: every number must arrive, in order.
    Strict,
    /// Commands: a number can be missing because the command expired unsent.
    Lenient,
}

/// What the arrival of one numbered item means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arrival<T> {
    /// The item and any buffered ones that follow it now, in order.
    Applied(Vec<T>),
    /// Already applied or already buffered.
    Duplicate,
    /// Ahead of a gap: ask the host for numbers `from` to `to`, inclusive.
    Gap { from: u64, to: u64 },
}

/// One stream's position.
pub struct Tracker<T> {
    mode: Mode,
    next: u64,
    highest: u64,
    capacity: usize,
    buffer: BTreeMap<u64, T>,
}

impl<T> Tracker<T> {
    /// A stream that starts at number 1 and buffers at most `capacity` items ahead of a gap.
    pub fn new(mode: Mode, capacity: usize) -> Self {
        Self::resume(mode, 1, capacity)
    }

    /// A stream that has applied everything before `next`, as a controller that comes back.
    pub fn resume(mode: Mode, next: u64, capacity: usize) -> Self {
        Self {
            mode,
            next,
            highest: next.saturating_sub(1),
            capacity,
            buffer: BTreeMap::new(),
        }
    }

    /// The number that follows the last one applied (strict streams).
    pub fn next_expected(&self) -> u64 {
        self.next
    }

    /// The highest number seen (lenient streams).
    pub fn highest(&self) -> u64 {
        self.highest
    }

    /// Takes the item numbered `seq`. A strict stream applies it when it is the next one, calls
    /// it a duplicate when it was applied or buffered before, and otherwise keeps it (if the
    /// buffer has room) and names the first missing run. A lenient stream applies every item.
    pub fn apply(&mut self, seq: u64, item: T) -> Arrival<T> {
        self.highest = self.highest.max(seq);
        if self.mode == Mode::Lenient {
            return Arrival::Applied(vec![item]);
        }
        if seq < self.next {
            return Arrival::Duplicate;
        }
        if seq == self.next {
            let mut ready = vec![item];
            self.next += 1;
            while let Some(following) = self.buffer.remove(&self.next) {
                ready.push(following);
                self.next += 1;
            }
            return Arrival::Applied(ready);
        }
        if self.buffer.contains_key(&seq) {
            return Arrival::Duplicate;
        }
        if self.buffer.len() < self.capacity {
            self.buffer.insert(seq, item);
        }
        let first_ahead = self
            .buffer
            .keys()
            .next()
            .copied()
            .map_or(seq, |k| k.min(seq));
        Arrival::Gap {
            from: self.next,
            to: first_ahead - 1,
        }
    }
}

/// The trackers of many streams, made when a stream is first seen: the key is, for commands, the
/// sender and the session, so two controllers on one session cannot collide.
pub struct Streams<K: Ord + Clone, T> {
    mode: Mode,
    capacity: usize,
    trackers: BTreeMap<K, Tracker<T>>,
}

impl<K: Ord + Clone, T> Streams<K, T> {
    pub fn new(mode: Mode, capacity: usize) -> Self {
        Self {
            mode,
            capacity,
            trackers: BTreeMap::new(),
        }
    }

    pub fn apply(&mut self, key: &K, seq: u64, item: T) -> Arrival<T> {
        let (mode, capacity) = (self.mode, self.capacity);
        self.trackers
            .entry(key.clone())
            .or_insert_with(|| Tracker::new(mode, capacity))
            .apply(seq, item)
    }
}

#[cfg(test)]
#[path = "sequence_tests.rs"]
mod tests;
