//! The gate for the window's commands while an agent has pointer and keyboard (spec 126 FR-016,
//! FR-017, `contracts/input-gate.md`).
//!
//! A click of the agent looks like a click of the user. So while one operates the device, the
//! window's commands are refused at the one place they all pass (`vault_gate/invoke.rs`), unless
//! they are listed (`gate_lists.rs`). A command added later is refused without anyone remembering
//! to do so.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::gate_lists::{ALWAYS, BY_RIGHT};
use crate::chat::tools::action_tool::ActionEffect;
use crate::locks::lock_or_recover;
use crate::mcp_server::grants::{covers_whole_area, Rights};

/// What the agent sent last may still be on its way to the window for this long.
pub const ARRIVAL: Duration = Duration::from_millis(500);

/// A scope of the action catalog, and whether the command only reads there.
#[derive(Debug, Clone, Copy)]
pub(super) struct Area(pub &'static str, pub ActionEffect);

/// Whose session it is that has pointer and keyboard.
#[derive(Debug, Clone)]
pub enum Operator {
    /// An agent of this vault, with the rights of its profile.
    Here { agent: String, rights: Box<Rights> },
    /// Another vault's process or another program: no right of this vault says anything about it.
    Elsewhere,
}

/// One question to the window whether it has worked off its input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoundTrip(u64);

#[derive(Debug, Default)]
enum State {
    #[default]
    Open,
    Closed {
        operator: Operator,
        /// When the system took the agent's last input; `None` while it may send more.
        quiet_since: Option<Instant>,
        asked: Option<RoundTrip>,
    },
}

#[derive(Default)]
struct Inner {
    state: State,
    /// Numbers the round trips, so that a late answer to an old one opens nothing.
    last: u64,
}

/// Cheap to clone; every clone is the same gate. Open until somebody closes it.
#[derive(Clone, Default)]
pub struct DesktopGate(Arc<Mutex<Inner>>);

impl DesktopGate {
    /// Closes it at once, or takes over newly read rights while it is closed.
    pub fn close(&self, operator: Operator) {
        lock_or_recover(&self.0).state = State::Closed {
            operator,
            quiet_since: None,
            asked: None,
        };
    }

    /// The agent sends nothing more: its session is paused or over. `since` is when the system took
    /// its last input. The gate stays closed until [`Self::finish_round_trip`].
    pub fn quiet(&self, since: Instant) {
        if let State::Closed {
            quiet_since, asked, ..
        } = &mut lock_or_recover(&self.0).state
        {
            *quiet_since = Some(since);
            *asked = None;
        }
    }

    /// Starts asking the window. `None` while the agent's last input may still arrive, and when the
    /// gate is open.
    pub fn begin_round_trip(&self, now: Instant) -> Option<RoundTrip> {
        let mut inner = lock_or_recover(&self.0);
        let next = RoundTrip(inner.last + 1);
        let State::Closed {
            quiet_since: Some(since),
            asked,
            ..
        } = &mut inner.state
        else {
            return None;
        };
        if now.saturating_duration_since(*since) < ARRIVAL {
            return None;
        }
        *asked = Some(next);
        inner.last = next.0;
        Some(next)
    }

    /// The window answered: what it got before is worked off. Opens the gate if the answer belongs to
    /// the last question and the agent stayed quiet since; returns whether it did.
    pub fn finish_round_trip(&self, answered: RoundTrip) -> bool {
        let mut inner = lock_or_recover(&self.0);
        let opens =
            matches!(&inner.state, State::Closed { asked: Some(asked), .. } if *asked == answered);
        if opens {
            inner.state = State::Open;
        }
        opens
    }

    pub fn is_open(&self) -> bool {
        matches!(lock_or_recover(&self.0).state, State::Open)
    }

    /// Whether `command` of the window may run now. A refusal is logged.
    pub fn admits(&self, command: &str) -> bool {
        let inner = lock_or_recover(&self.0);
        let State::Closed { operator, .. } = &inner.state else {
            return true;
        };
        if runs(command, operator) {
            return true;
        }
        let agent = match operator {
            Operator::Here { agent, .. } => agent,
            Operator::Elsewhere => "another program",
        };
        log::warn!("desktop gate: refused {command} while {agent} has pointer and keyboard");
        false
    }
}

/// The decision for a closed gate.
fn runs(command: &str, operator: &Operator) -> bool {
    if ALWAYS.contains(&command) {
        return true;
    }
    let Operator::Here { rights, .. } = operator else {
        return false;
    };
    BY_RIGHT
        .iter()
        .find(|(name, _)| *name == command)
        .is_some_and(|(_, Area(scope, effect))| covers_whole_area(rights, scope, *effect))
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
