//! The intake: what happens to a sealed message that reaches the host, in a fixed order
//! (contracts/protocol.md, tasks T017):
//!
//! 1. open the seal (a failure is dropped and logged),
//! 2. parse the envelope (an unparseable one, or one of an unknown version, is dropped and logged),
//! 3. a type that is no command is logged and ignored, never fatal,
//! 4. the sender must be on the list (`notAllowed` once per sender, then only counted: `unlisted.rs`),
//! 5. the `(sender, nonce)` (`replay` for the first copy; a later copy is dropped unlogged); every
//!    command that reaches this step spends its nonce, whatever the answer,
//! 6. the validity at `max(clock, high-water mark)` (`clockSkew`, `expired`, `validityTooLong`),
//! 7. the body (`malformed`, `startFieldNotAllowed`), then the handler of the command.
//!
//! Every command that passed step 3 gets one `result` sealed to its sender, numbered in that
//! sender's result stream, and a row in the command log; an `output` that needs an upload gets its
//! result when the upload ends (contracts/protocol.md, "Outputs"). The nonce, the effect of the handler,
//! the result and the log row are written in one transaction. What has to reach the agent is
//! handed on after that commit, in the order of the commits (contracts/protocol.md, "Delivery to
//! the agent"). A command whose transaction the store cannot write is refused `storeUnavailable`
//! later: its refusal is held until the tick's probe commits (`held.rs`, FR-018).

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::config::HostConfig;
use super::held::{Held, HeldRefusal};
use super::log::{self, LogOutcome};
use super::results::{self, Answer};
use super::store::{Store, StoreError, Tx};
use super::unlisted;
use crate::agent_host::protocol::clock::Clock;
use crate::agent_host::protocol::envelope::{
    Class, Command, Envelope, MessageType, Outcome, ParseError, Reason,
};
use crate::agent_host::protocol::seal::{PeerKey, Seal};
use crate::agent_host::protocol::validity;

/// A command that passed the checks of the intake, handed to its handler.
pub struct Call<'a> {
    pub sender: PeerKey,
    /// The session the envelope names; `None` on the control stream.
    pub session: Option<&'a str>,
    pub command: &'a Command,
    /// The nonce of the command: what its result names in `of`.
    pub nonce: &'a str,
    /// The effective time of the intake: `max(clock, high-water mark)`.
    pub now_ms: i64,
}

/// Work that may run only once the command is committed; it is given the id of the command's
/// log row, which is `accepted-pending` until the work settles it.
pub struct AfterCommit {
    work: Option<Box<dyn FnOnce(i64) + Send + Sync>>,
    rollback: Option<Box<dyn FnOnce() + Send + Sync>>,
}

impl AfterCommit {
    pub fn new(work: impl FnOnce(i64) + Send + Sync + 'static) -> Self {
        Self {
            work: Some(Box::new(work)),
            rollback: None,
        }
    }

    pub(crate) fn with_rollback(
        work: impl FnOnce(i64) + Send + Sync + 'static,
        rollback: impl FnOnce() + Send + Sync + 'static,
    ) -> Self {
        Self {
            work: Some(Box::new(work)),
            rollback: Some(Box::new(rollback)),
        }
    }

    fn run(mut self, log_id: i64) {
        self.rollback.take();
        if let Some(work) = self.work.take() {
            work(log_id);
        }
    }
}

impl Drop for AfterCommit {
    fn drop(&mut self) {
        if let Some(rollback) = self.rollback.take() {
            rollback();
        }
    }
}

impl fmt::Debug for AfterCommit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AfterCommit")
    }
}

/// What a handler answers.
#[derive(Debug)]
pub enum Reply {
    /// The command ran; `data` is the `data` of the result.
    Accepted(Option<Value>),
    /// The command is accepted and its effect on the host is written; what still has to reach
    /// the agent runs after the commit. The result says `accepted`, the log `accepted-pending`.
    Pending(Option<Value>, AfterCommit),
    /// The command is accepted, but its result comes later: the work after the commit appends it
    /// and settles the log row, which stays `accepted-pending` with the nonce until then.
    Deferred(AfterCommit),
    Refused(Reason),
    /// Refused, with `data` in the result (`outdated` names `since`).
    RefusedWith(Reason, Value),
}

impl Reply {
    fn is_accepted(&self) -> bool {
        !matches!(self, Self::Refused(_) | Self::RefusedWith(..))
    }
}

/// Runs one kind of command. It runs inside a savepoint in the transaction that records the nonce,
/// result and log row; writes made by a refused handler reply are rolled back.
pub trait Handler: Send + Sync {
    fn handle(&self, tx: &Tx<'_>, call: &Call<'_>) -> Result<Reply, StoreError>;
}

/// Why a message was dropped without a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dropped {
    /// The seal did not open: damaged, or not sealed to this host.
    Seal,
    Parse(ParseError),
    /// The store could not be written and the refusal is not held: the sender is not accepted,
    /// or `MAX_HELD_RESULTS` refusals are held already. The diagnostic log names it.
    StoreUnavailable,
    /// The sender is not on the list and has had its one `notAllowed` result, or has no row of its
    /// own: the message is only counted (`unlisted.rs`, FR-009).
    Unlisted,
    /// A replay nonce was already refused once; further copies are dropped without a result or log row.
    Replay,
}

/// What the intake did with a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Received {
    Dropped(Dropped),
    /// Logged and ignored: a type this version does not know, or one that is no command.
    Ignored,
    /// The command was answered: the number of the result in the sender's result stream.
    Answered {
        result_seq: u64,
        outcome: Outcome,
        reason: Option<Reason>,
    },
    /// The command was accepted; its result follows when the work it started ends.
    Deferred,
    /// The store could not be written: the command is refused `storeUnavailable` once the tick's
    /// probe commits.
    Held,
}

pub struct Intake {
    store: Arc<Store>,
    seal: Arc<dyn Seal>,
    clock: Clock,
    config: HostConfig,
    skew_tolerance_ms: i64,
    handlers: HashMap<MessageType, Arc<dyn Handler>>,
    /// Held from the transaction of a command until its after-commit work was handed on, so that
    /// this work runs in the order of the commits.
    order: Mutex<()>,
    held: Held,
}

impl Intake {
    pub fn new(
        store: Arc<Store>,
        seal: Arc<dyn Seal>,
        clock: Clock,
        config: HostConfig,
    ) -> Result<Self, StoreError> {
        let skew_tolerance_ms = store.skew_tolerance_ms()?;
        Ok(Self {
            store,
            seal,
            clock,
            config,
            skew_tolerance_ms,
            handlers: HashMap::new(),
            order: Mutex::new(()),
            held: Held::default(),
        })
    }

    /// Registers the handler of one command type. A command without a handler is refused as
    /// `malformed`: this version of the host does not run it.
    pub fn register(&mut self, kind: MessageType, handler: Arc<dyn Handler>) {
        debug_assert_eq!(kind.class(), Class::Command, "only commands have handlers");
        self.handlers.insert(kind, handler);
    }

    /// The host's periodic 60-second tick: the probe, which advances the durable clock high-water
    /// mark, then the refusals held while the store could not be written, then the removal of
    /// results, read-only log rows and rows of ignored messages older than 30 days. An error that
    /// [`StoreError::is_unavailable`] means the store still cannot be written. The caller owns the
    /// timer so tests can drive it with their manual clock.
    pub fn tick(&self) -> Result<i64, StoreError> {
        let mark = self.store.probe((self.clock)())?;
        self.held.append(&self.store, self.seal.as_ref(), mark)?;
        self.store.prune()?;
        Ok(mark)
    }

    /// Takes one sealed message from the relay.
    pub fn receive(&self, sealed: &[u8]) -> Result<Received, StoreError> {
        let opened = match self.seal.open(sealed) {
            Ok(opened) => opened,
            Err(error) => {
                ::log::warn!("agent host: dropped a message, the seal did not open: {error}");
                return Ok(Received::Dropped(Dropped::Seal));
            }
        };
        let sender = opened.from;
        let envelope = match Envelope::parse(&opened.plaintext) {
            Ok(envelope) => envelope,
            Err(error) => {
                ::log::warn!("agent host: dropped a message, the envelope is not valid: {error}");
                return Ok(Received::Dropped(Dropped::Parse(error)));
            }
        };
        let kind = match envelope.message_type() {
            Some(kind) if kind.class() == Class::Command => kind,
            _ if !self.config.is_accepted(&sender) => {
                self.unlisted(sender, &envelope, None)?;
                return Ok(Received::Ignored);
            }
            _ => {
                let now = (self.clock)();
                let logged = self.store.transaction(|tx| {
                    log::record(
                        tx,
                        now,
                        &sender,
                        envelope.session.as_deref(),
                        &envelope.kind,
                        LogOutcome::Ignored,
                        None,
                    )
                });
                match logged {
                    Ok(_) => {}
                    Err(error) if error.is_unavailable() => ::log::warn!(
                        "agent host: ignored a message of type {}, the store cannot be written: {error}",
                        envelope.kind
                    ),
                    Err(error) => return Err(error),
                }
                return Ok(Received::Ignored);
            }
        };
        self.answer(sender, &envelope, kind)
    }

    fn answer(
        &self,
        sender: PeerKey,
        envelope: &Envelope,
        kind: MessageType,
    ) -> Result<Received, StoreError> {
        let _order = self
            .order
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.config.is_accepted(&sender) {
            return self.unlisted(sender, envelope, Some(kind));
        }
        let clock_now = (self.clock)();
        // Persist the observation separately: a later refusal or failure to seal its result must
        // not roll back the host's monotonic clock.
        let raised = match self.store.raise_time(clock_now) {
            Err(error) if error.is_unavailable() => {
                return Ok(self.hold(sender, envelope, kind, clock_now, &error));
            }
            raised => raised?,
        };
        let answered = self.store.transaction(|tx| {
            // Another command may have raised the mark between the durable write above and this
            // transaction acquiring the store lock.
            let effective = tx.time_high_water_ms()?.max(raised);
            let session = envelope.session.as_deref();
            let reply = if tx.contains_nonce(&sender, &envelope.nonce)? {
                if !tx.note_replay(&sender, &envelope.nonce)? {
                    return Ok((Received::Dropped(Dropped::Replay), None));
                }
                Reply::Refused(Reason::Replay)
            } else if let Err(reason) = validity::check(
                envelope,
                kind,
                effective,
                &self.config.policy(self.skew_tolerance_ms),
            ) {
                // A command refused by the validity check spends its nonce too: a copy of one
                // refused `clockSkew` is a `replay` once the host clock caught up.
                tx.record_nonce(&sender, &envelope.nonce, envelope.expires_at)?;
                Reply::Refused(reason)
            } else {
                // A refused command spends its nonce as well, so that a copy of it cannot run
                // once the reason is gone (contracts/protocol.md, "Nonces"). The transaction lock
                // prevents another command from inserting this nonce after the check above; if
                // that invariant is broken, abort so no handler effect commits.
                if !tx.record_nonce(&sender, &envelope.nonce, envelope.expires_at)? {
                    return Err(StoreError::Corrupt(
                        "nonce appeared during command transaction",
                    ));
                }
                match Command::parse(kind, &envelope.body) {
                    Err(reason) => Reply::Refused(reason),
                    Ok(command) => match self.handlers.get(&kind) {
                        None => Reply::Refused(Reason::Malformed),
                        Some(handler) => tx.handler_savepoint(
                            || {
                                handler.handle(
                                    tx,
                                    &Call {
                                        sender,
                                        session,
                                        command: &command,
                                        nonce: &envelope.nonce,
                                        now_ms: effective,
                                    },
                                )
                            },
                            Reply::is_accepted,
                        )?,
                    },
                }
            };
            let (answer, after) = match reply {
                Reply::Accepted(data) => (Some((Outcome::Accepted, None, data)), None),
                Reply::Pending(data, after) => (Some((Outcome::Accepted, None, data)), Some(after)),
                Reply::Deferred(after) => (None, Some(after)),
                Reply::Refused(reason) => (Some((Outcome::Refused, Some(reason), None)), None),
                Reply::RefusedWith(reason, data) => {
                    (Some((Outcome::Refused, Some(reason), Some(data))), None)
                }
            };
            let received = match answer {
                None => Received::Deferred,
                Some((outcome, reason, data)) => {
                    let result_seq = results::append(
                        tx,
                        self.seal.as_ref(),
                        &sender,
                        kind.as_str(),
                        Answer {
                            of: &envelope.nonce,
                            outcome,
                            reason,
                            data,
                        },
                        effective,
                    )?;
                    Received::Answered {
                        result_seq,
                        outcome,
                        reason,
                    }
                }
            };
            let (logged, reason) = match &received {
                Received::Answered {
                    outcome: Outcome::Refused,
                    reason,
                    ..
                } => (LogOutcome::Refused, *reason),
                _ if after.is_some() => (LogOutcome::AcceptedPending, None),
                _ => (LogOutcome::Accepted, None),
            };
            let log_id = log::record(
                tx,
                effective,
                &sender,
                session,
                kind.as_str(),
                logged,
                reason,
            )?;
            if received == Received::Deferred {
                log::remember_nonce(tx, log_id, &envelope.nonce)?;
            }
            Ok((received, after.map(|after| (after, log_id))))
        });
        let (received, after) = match answered {
            Err(error) if error.is_unavailable() => {
                return Ok(self.hold(sender, envelope, kind, clock_now, &error));
            }
            answered => answered?,
        };
        if let Some((work, log_id)) = after {
            work.run(log_id);
        }
        Ok(received)
    }

    /// Counts a message from a sender that is not on the list (`unlisted.rs`) and, for its first
    /// command while it has a row of its own, appends its one `notAllowed` result; nothing else
    /// of the message is written, and nothing is held when the store cannot be written.
    fn unlisted(
        &self,
        sender: PeerKey,
        envelope: &Envelope,
        command: Option<MessageType>,
    ) -> Result<Received, StoreError> {
        let now = (self.clock)();
        let counted = self.store.transaction(|tx| {
            let effective = tx.time_high_water_ms()?.max(now);
            let answer =
                unlisted::count(tx, &sender, &envelope.kind, command.is_some(), effective)?;
            match command {
                Some(kind) if answer => Ok(Received::Answered {
                    result_seq: results::append(
                        tx,
                        self.seal.as_ref(),
                        &sender,
                        kind.as_str(),
                        Answer {
                            of: &envelope.nonce,
                            outcome: Outcome::Refused,
                            reason: Some(Reason::NotAllowed),
                            data: None,
                        },
                        effective,
                    )?,
                    outcome: Outcome::Refused,
                    reason: Some(Reason::NotAllowed),
                }),
                Some(_) => Ok(Received::Dropped(Dropped::Unlisted)),
                None => Ok(Received::Ignored),
            }
        });
        match counted {
            Err(error) if error.is_unavailable() => {
                ::log::warn!(
                    "agent host: the store cannot be written ({error}); a message of a sender not on the list is not counted"
                );
                Ok(Received::Dropped(Dropped::StoreUnavailable))
            }
            counted => counted,
        }
    }

    /// Holds the refusal of a command the store could not write, if its sender is accepted and
    /// there is room; the diagnostic log names it either way.
    fn hold(
        &self,
        sender: PeerKey,
        envelope: &Envelope,
        kind: MessageType,
        at: i64,
        error: &StoreError,
    ) -> Received {
        let held = self.config.is_accepted(&sender)
            && self.held.hold(HeldRefusal {
                sender,
                session: envelope.session.clone(),
                kind,
                nonce: envelope.nonce.clone(),
                at,
            });
        let kind = kind.as_str();
        if held {
            ::log::warn!("agent host: the store cannot be written ({error}); a {kind} command is refused storeUnavailable when it can");
            Received::Held
        } else {
            ::log::warn!("agent host: the store cannot be written ({error}); a {kind} command gets no result");
            Received::Dropped(Dropped::StoreUnavailable)
        }
    }
}

#[cfg(test)]
#[path = "intake_tests.rs"]
mod tests;
