//! The answer at the machine (amendment 2026-12-22, spec FR-012a; contracts/protocol.md,
//! "Delivery to the agent"): the person answered a question at the machine, and the adapter says
//! so with an `answered` line, or the agent refuses a controller's answer with
//! `AgentError::AlreadyAnswered`. The first answer that reaches the agent counts: the request is
//! answered by the machine, and a controller's answer that was not delivered yet is `cancelled`.

use serde_json::json;

use super::agent::Line;
use super::control_queue::Overtaken;
use super::input::MACHINE;
use super::log::{self, LogOutcome};
use super::request_store::RequestState;
use super::sessions::{HeldSettlement, Sessions};
use super::store::{StoreError, Tx};
use crate::agent_host::protocol::envelope::MessageType;

impl Sessions {
    /// Takes an `answered` line of the agent of session `id`. An open request is answered by the
    /// machine; one a controller answered whose answer is not delivered yet gets a second
    /// `answered` by the machine, and that answer, if it still waits, is cancelled with it. For any
    /// other request the line is a `raw` step.
    pub(crate) fn record_machine_answer(
        &self,
        id: &str,
        request_id: &str,
    ) -> Result<(), StoreError> {
        // An answer that is committed is in its queue too once this is held.
        let order = self.store().command_order();
        let queue = self.queues().get(id);
        let overtaken = queue
            .as_ref()
            .map_or(Overtaken::None, |queue| queue.overtake_answer(request_id));
        let now = self.now();
        let taken = self.store().transaction(|tx| {
            let take = match tx.request_state(id, request_id)? {
                Some(RequestState::Open) => true,
                Some(RequestState::Answered) => {
                    overtaken != Overtaken::None && !tx.answered_at_machine(id, request_id)?
                }
                _ => false,
            };
            if !take {
                return Ok(false);
            }
            if let Overtaken::Waiting(job) = &overtaken {
                log::settle_in(tx, job.log_id, LogOutcome::Cancelled)?;
            }
            self.answer_at_machine(tx, id, request_id, now)?;
            Ok(true)
        });
        let taken = match taken {
            Ok(taken) => taken,
            Err(error) => {
                if let (Some(queue), Overtaken::Waiting(job)) = (queue, overtaken) {
                    queue.keep_cancelled(job);
                }
                return Err(error);
            }
        };
        drop(order);
        if !taken {
            let line = Line::Answered {
                request: request_id.to_owned(),
            };
            return self.record_step(id, &line);
        }
        self.wake();
        Ok(())
    }

    /// Settles a controller's `answer` the agent refused with `AlreadyAnswered`: it is
    /// `cancelled`, and its request is answered by the machine if the adapter's line has not said
    /// so yet. The request stays answered, the session goes on. A store that cannot be written
    /// keeps the settlement for [`Sessions::retry_held`].
    pub(crate) fn refused_as_answered(
        &self,
        id: &str,
        log_id: i64,
        request_id: &str,
    ) -> Result<(), StoreError> {
        let held = HeldSettlement::AnsweredAtMachine {
            log_id,
            request_id: request_id.to_owned(),
        };
        let now = self.now();
        let written = self
            .store()
            .transaction(|tx| self.settle_held_in(tx, id, &held, now));
        match written {
            Ok(()) => self.wake(),
            Err(error) => {
                if error.is_unavailable() {
                    self.hold_settlements(id, [held]);
                }
                return Err(error);
            }
        }
        Ok(())
    }

    /// Writes one settlement that is, or would be, held.
    pub(crate) fn settle_held_in(
        &self,
        tx: &Tx<'_>,
        id: &str,
        held: &HeldSettlement,
        now: i64,
    ) -> Result<(), StoreError> {
        match held {
            HeldSettlement::Log(log_id, outcome) => log::settle_in(tx, *log_id, *outcome),
            HeldSettlement::AnsweredAtMachine { log_id, request_id } => {
                log::settle_in(tx, *log_id, LogOutcome::Cancelled)?;
                if tx.request_state(id, request_id)? == Some(RequestState::Answered)
                    && !tx.answered_at_machine(id, request_id)?
                {
                    self.answer_at_machine(tx, id, request_id, now)?;
                }
                Ok(())
            }
        }
    }

    /// Marks the request answered by the machine with its `answered` event and, when no request
    /// stays open, the `state` event back to `running`.
    fn answer_at_machine(
        &self,
        tx: &Tx<'_>,
        id: &str,
        request_id: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        if !tx.answer_request_at_machine(id, request_id, now)? {
            return Err(StoreError::Corrupt(
                "a request to answer at the machine is closed",
            ));
        }
        let body = json!({ "requestId": request_id, "by": MACHINE });
        self.append(tx, id, MessageType::Answered, &body, now)?;
        if tx.open_requests(id)? == 0 {
            self.change_state(tx, id, "waiting", "running", now)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "machine_answer_tests.rs"]
mod tests;
