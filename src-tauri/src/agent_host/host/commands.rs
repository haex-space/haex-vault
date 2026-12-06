//! The intake: what happens to a sealed message that reaches the host, in a fixed order
//! (contracts/protocol.md, tasks T017):
//!
//! 1. open the seal (a failure is dropped and logged),
//! 2. parse the envelope (an unparseable one, or one of an unknown version, is dropped and logged),
//! 3. a type that is no command is logged and ignored, never fatal,
//! 4. the sender must be on the list (`notAllowed`),
//! 5. the validity at `max(clock, high-water mark)` (`clockSkew`, `expired`, `validityTooLong`),
//! 6. the `(sender, nonce)` (`replay`),
//! 7. the body (`malformed`, `startFieldNotAllowed`), then the handler of the command.
//!
//! Every command that passed step 3 gets one `result` sealed to its sender, numbered in that
//! sender's result stream, and a row in the command log. The nonce, the effect of the handler,
//! the result and the log row are written in one transaction.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{json, Value};

use super::config::HostConfig;
use super::log::{self, LogOutcome};
use super::store::{Store, StoreError, Tx};
use crate::agent_host::protocol::clock::Clock;
use crate::agent_host::protocol::envelope::{
    Class, Command, Envelope, MessageType, Outcome, ParseError, Reason,
};
use crate::agent_host::protocol::limits::EVENT_VALIDITY_MS;
use crate::agent_host::protocol::seal::{PeerKey, Seal};
use crate::agent_host::protocol::validity;

/// A command that passed the checks of the intake, handed to its handler.
pub struct Call<'a> {
    pub sender: PeerKey,
    /// The session the envelope names; `None` on the control stream.
    pub session: Option<&'a str>,
    pub command: &'a Command,
    /// The effective time of the intake: `max(clock, high-water mark)`.
    pub now_ms: i64,
}

/// What a handler answers.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// The command ran; `data` is the `data` of the result.
    Accepted(Option<Value>),
    Refused(Reason),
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
}

pub struct Intake {
    store: Arc<Store>,
    seal: Arc<dyn Seal>,
    clock: Clock,
    config: HostConfig,
    skew_tolerance_ms: i64,
    handlers: HashMap<MessageType, Arc<dyn Handler>>,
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
        })
    }

    /// Registers the handler of one command type. A command without a handler is refused as
    /// `malformed`: this version of the host does not run it.
    pub fn register(&mut self, kind: MessageType, handler: Arc<dyn Handler>) {
        debug_assert_eq!(kind.class(), Class::Command, "only commands have handlers");
        self.handlers.insert(kind, handler);
    }

    /// Advances the durable clock high-water mark from the host's periodic 60-second tick.
    /// The caller owns the timer so tests can drive it with their manual clock.
    pub fn tick(&self) -> Result<i64, StoreError> {
        self.store.raise_time((self.clock)())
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
            _ => {
                let now = (self.clock)();
                self.store.transaction(|tx| {
                    log::record(
                        tx,
                        now,
                        &sender,
                        envelope.session.as_deref(),
                        &envelope.kind,
                        LogOutcome::Ignored,
                        None,
                    )
                })?;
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
        let clock_now = (self.clock)();
        // Persist the observation separately: a later refusal or failure to seal its result must
        // not roll back the host's monotonic clock.
        let raised = self.store.raise_time(clock_now)?;
        self.store.transaction(|tx| {
            // Another command may have raised the mark between the durable write above and this
            // transaction acquiring the store lock.
            let effective = tx.time_high_water_ms()?.max(raised);
            let session = envelope.session.as_deref();
            let reply = if !self.config.is_accepted(&sender) {
                Reply::Refused(Reason::NotAllowed)
            } else if let Err(reason) = validity::check(
                envelope,
                kind,
                effective,
                &self.config.policy(self.skew_tolerance_ms),
            ) {
                Reply::Refused(reason)
            } else if tx.contains_nonce(&sender, &envelope.nonce)? {
                Reply::Refused(Reason::Replay)
            } else {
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
                                        now_ms: effective,
                                    },
                                )
                            },
                            |reply| matches!(reply, Reply::Accepted(_)),
                        )?,
                    },
                }
            };
            if matches!(&reply, Reply::Accepted(_))
                && !tx.record_nonce(&sender, &envelope.nonce, envelope.expires_at)?
            {
                // The transaction lock prevents another command from inserting this nonce after
                // the check above. If that invariant is broken, abort so no handler effect commits.
                return Err(StoreError::Corrupt(
                    "nonce appeared during command transaction",
                ));
            }
            let (outcome, reason, data) = match reply {
                Reply::Accepted(data) => (Outcome::Accepted, None, data),
                Reply::Refused(reason) => (Outcome::Refused, Some(reason), None),
            };
            let mut body = json!({ "of": envelope.nonce, "outcome": outcome });
            if let Some(reason) = reason {
                body["reason"] = json!(reason);
            }
            if let Some(data) = data {
                body["data"] = data;
            }
            let result_seq =
                tx.append_result(&sender, kind.as_str(), &body, effective, &mut |seq| {
                    let result = Envelope::new(
                        None,
                        seq,
                        MessageType::Result,
                        effective,
                        effective.saturating_add(EVENT_VALIDITY_MS),
                        body.clone(),
                    );
                    let bytes = result.to_bytes().map_err(|e| e.to_string())?;
                    self.seal
                        .seal(&sender, &bytes, effective)
                        .map_err(|e| e.to_string())
                })?;
            let logged = if outcome == Outcome::Accepted {
                LogOutcome::Accepted
            } else {
                LogOutcome::Refused
            };
            log::record(
                tx,
                effective,
                &sender,
                session,
                kind.as_str(),
                logged,
                reason,
            )?;
            Ok(Received::Answered {
                result_seq,
                outcome,
                reason,
            })
        })
    }
}

#[cfg(test)]
#[path = "intake_tests.rs"]
mod tests;
