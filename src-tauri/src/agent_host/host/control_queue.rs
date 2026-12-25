//! The delivery of accepted commands to the agent (contracts/protocol.md, "Delivery to the
//! agent"). Each running session has two lanes: `answer` and `instruction` wait in a bounded
//! queue and reach the agent one at a time, in the order they were accepted; `interrupt` and
//! `stop` have a lane of their own that does not wait for the first one, and when one of them is
//! delivered the commands still waiting in the queue are cancelled. A session started by a
//! command has its lanes from the commit of the `start`: what arrives while its agent launches
//! waits there, and a `stop` taken before the launch ends the session without one. The lanes live
//! in memory; the log row of each command is the durable record of what became of it.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

use super::agent::AgentControl;
use super::log::LogOutcome;
use super::sessions::Sessions;
use super::store::{StoreError, Tx};

/// What a command asks of the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    Answer { request_id: String, text: String },
    Instruct(String),
    Interrupt,
    Stop,
}

impl Call {
    fn has_priority(&self) -> bool {
        matches!(self, Self::Interrupt | Self::Stop)
    }
}

/// An accepted command on its way to the agent, with the id of its log row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub log_id: i64,
    pub call: Call,
}

#[derive(Default)]
struct Lanes {
    waiting: VecDeque<Job>,
    priority: VecDeque<Job>,
    /// An `answer` or `instruct` call is with the agent.
    running: bool,
    /// An `interrupt` or `stop` call is with the agent.
    priority_running: bool,
    /// A stop has entered its write transaction but has not committed or rolled back yet.
    stop_reservations: usize,
    /// Interrupts in a write transaction but not yet handed to the queue.
    priority_reservations: usize,
    /// Counts the `interrupt` and `stop` calls delivered: a call that fails while this changed
    /// was overtaken and does not end the session.
    overtaken: u64,
    stop_accepted: bool,
    stop_delivered: bool,
    /// The session ended: nothing more is delivered.
    closed: bool,
    cancelled: Vec<Job>,
}

/// The lanes of one session.
pub struct Queue {
    lanes: Mutex<Lanes>,
    waiting_ready: Notify,
    priority_ready: Notify,
}

impl Queue {
    // Not `crate::locks`: agent_host/host imports nothing of the app (ADR 0033).
    #[allow(clippy::disallowed_methods)]
    fn lanes(&self) -> MutexGuard<'_, Lanes> {
        self.lanes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The `answer` and `instruction` commands not yet through: waiting, and the one being
    /// delivered.
    pub fn pending(&self) -> usize {
        let lanes = self.lanes();
        lanes.waiting.len() + usize::from(lanes.running)
    }

    /// Whether the session still takes `answer`, `instruction`, `interrupt` and `stop`: it has
    /// not ended and no `stop` was accepted.
    pub fn takes_commands(&self) -> bool {
        let lanes = self.lanes();
        !lanes.closed && !lanes.stop_accepted && lanes.stop_reservations == 0
    }

    /// Keeps the launch decision closed until an accepted stop commits or rolls back.
    pub fn reserve_stop(&self) -> bool {
        let mut lanes = self.lanes();
        if lanes.closed || lanes.stop_accepted || lanes.stop_reservations > 0 {
            return false;
        }
        lanes.stop_reservations += 1;
        true
    }

    pub fn reserve_interrupt(&self, limit: usize) -> bool {
        let mut lanes = self.lanes();
        if lanes.closed
            || lanes.stop_accepted
            || lanes.stop_reservations > 0
            || lanes.priority.len()
                + usize::from(lanes.priority_running)
                + lanes.priority_reservations
                >= limit
        {
            return false;
        }
        lanes.priority_reservations += 1;
        true
    }

    pub fn release_interrupt_reservation(&self) {
        let mut lanes = self.lanes();
        lanes.priority_reservations = lanes.priority_reservations.saturating_sub(1);
        drop(lanes);
        self.priority_ready.notify_one();
    }

    pub fn release_stop_reservation(&self) {
        let mut lanes = self.lanes();
        lanes.stop_reservations = lanes.stop_reservations.saturating_sub(1);
        drop(lanes);
        self.priority_ready.notify_one();
    }

    pub(super) async fn wait_for_launch_decision(&self) {
        self.priority_ready.notified().await;
    }

    pub(super) fn launch_decision(&self) -> LaunchDecision {
        let mut lanes = self.lanes();
        if lanes.closed {
            return LaunchDecision::Closed;
        }
        if lanes.stop_reservations > 0 {
            return LaunchDecision::Wait;
        }
        if lanes.stop_accepted {
            let at = lanes.priority.iter().position(|job| job.call == Call::Stop);
            return at
                .and_then(|at| lanes.priority.remove(at))
                .map_or(LaunchDecision::Closed, LaunchDecision::Stop);
        }
        LaunchDecision::Start
    }

    /// Whether a `stop` reached the agent: then its end is `done`, `stopped`.
    pub fn stop_delivered(&self) -> bool {
        self.lanes().stop_delivered
    }
}

pub(super) enum LaunchDecision {
    Closed,
    Wait,
    Start,
    Stop(Job),
}

/// The queues of the running sessions, by session id.
#[derive(Default)]
struct QueueMap {
    by_session: HashMap<String, Arc<Queue>>,
    closed: bool,
}

pub struct ControlQueues {
    by_session: Mutex<QueueMap>,
}

impl Default for ControlQueues {
    fn default() -> Self {
        Self {
            by_session: Mutex::new(QueueMap::default()),
        }
    }
}

impl ControlQueues {
    // Not `crate::locks`: agent_host/host imports nothing of the app (ADR 0033).
    #[allow(clippy::disallowed_methods)]
    fn map(&self) -> MutexGuard<'_, QueueMap> {
        self.by_session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The queue of a session whose agent runs on this host.
    pub fn get(&self, id: &str) -> Option<Arc<Queue>> {
        self.map().by_session.get(id).cloned()
    }

    /// Attaches and starts a session while shutdown is excluded by the same lock.
    pub(super) fn attach_with<T>(
        &self,
        id: &str,
        start: impl FnOnce(Arc<Queue>) -> T,
    ) -> Option<T> {
        let mut map = self.map();
        if map.closed {
            return None;
        }
        let queue = Arc::new(Queue {
            lanes: Mutex::new(Lanes::default()),
            waiting_ready: Notify::new(),
            priority_ready: Notify::new(),
        });
        map.by_session.insert(id.to_owned(), Arc::clone(&queue));
        Some(start(queue))
    }

    /// Runs `action` on the queue of session `id` while shutdown is excluded by the same lock;
    /// `None` when the host shuts down or the session has no queue.
    pub(super) fn attached<T>(&self, id: &str, action: impl FnOnce(Arc<Queue>) -> T) -> Option<T> {
        let map = self.map();
        if map.closed {
            return None;
        }
        map.by_session.get(id).cloned().map(action)
    }

    /// Runs a final launch failure update only while the host is still open.
    pub(super) fn while_open<T>(&self, action: impl FnOnce() -> T) -> Option<T> {
        let map = self.map();
        if map.closed {
            return None;
        }
        Some(action())
    }

    /// Closes every queue and drops what waits in them, without a record: the host shuts down,
    /// and recovery settles those commands when it opens again.
    fn close_all(&self) {
        let queues = {
            let mut map = self.map();
            map.closed = true;
            map.by_session
                .drain()
                .map(|(_, queue)| queue)
                .collect::<Vec<_>>()
        };
        for queue in queues {
            Self::close_queue(&queue);
        }
    }

    /// Closes the queue of a session and takes what still waits in it.
    pub(super) fn detach(&self, id: &str) -> Vec<Job> {
        let Some(queue) = self.map().by_session.get(id).cloned() else {
            return Vec::new();
        };
        let left = Self::close_queue(&queue);
        let mut lanes = queue.lanes();
        lanes.cancelled.extend(left);
        lanes.cancelled.clone()
    }

    pub(super) fn finish_detach(&self, id: &str) {
        if let Some(queue) = self.map().by_session.remove(id) {
            let mut lanes = queue.lanes();
            lanes.cancelled.clear();
        }
    }

    fn close_queue(queue: &Queue) -> Vec<Job> {
        let mut lanes = queue.lanes();
        lanes.closed = true;
        let mut left: Vec<Job> = lanes.waiting.drain(..).collect();
        left.extend(lanes.priority.drain(..));
        drop(lanes);
        queue.waiting_ready.notify_one();
        queue.priority_ready.notify_one();
        left
    }
}

/// Logs a command `cancelled` in `tx`; a cancelled answer closes its request, because the agent
/// never received it.
fn cancel_in(
    sessions: &Sessions,
    tx: &Tx<'_>,
    id: &str,
    job: &Job,
    reason: &str,
    now: i64,
) -> Result<(), StoreError> {
    super::log::settle_in(tx, job.log_id, LogOutcome::Cancelled)?;
    if let Call::Answer { request_id, .. } = &job.call {
        sessions.close_answered_request(tx, id, request_id, reason, now)?;
    }
    Ok(())
}

impl Sessions {
    /// Shuts the host down: no command reaches an agent any more and nothing is written after
    /// this; what was on its way is `accepted-pending` and recovery makes it `delivery-uncertain`.
    pub fn shutdown(&self) {
        self.queues().close_all();
        self.store().close();
    }

    /// Hands an accepted command, now committed, to the lanes of its session. Runs while the
    /// intake still holds its order, so the lanes see the commands in the order of the commits.
    pub(crate) fn deliver(&self, id: &str, job: Job) {
        let queue = self.queues().get(id);
        let queued = queue.as_ref().is_some_and(|queue| {
            let mut lanes = queue.lanes();
            if lanes.closed {
                return false;
            }
            if job.call.has_priority() {
                lanes.stop_accepted |= job.call == Call::Stop;
                if job.call == Call::Stop {
                    lanes.stop_reservations = lanes.stop_reservations.saturating_sub(1);
                    lanes.priority.push_front(job.clone());
                } else {
                    lanes.priority_reservations = lanes.priority_reservations.saturating_sub(1);
                    lanes.priority.push_back(job.clone());
                }
                drop(lanes);
                queue.priority_ready.notify_one();
            } else {
                lanes.waiting.push_back(job.clone());
                drop(lanes);
                queue.waiting_ready.notify_one();
            }
            true
        });
        if !queued {
            // The session ended between the commit and now.
            self.queues()
                .while_open(|| self.cancel(id, vec![job], "sessionEnded"));
        }
    }

    /// Logs the commands taken from the queue of session `id` `cancelled`, in the transaction
    /// `tx` that ends the session.
    pub(crate) fn cancel_queue_in(
        &self,
        tx: &Tx<'_>,
        id: &str,
        jobs: &[Job],
        now: i64,
    ) -> Result<(), StoreError> {
        for job in jobs {
            cancel_in(self, tx, id, job, "sessionEnded", now)?;
        }
        Ok(())
    }

    fn cancel(&self, id: &str, jobs: Vec<Job>, reason: &str) {
        if jobs.is_empty() {
            return;
        }
        let now = self.now();
        let written = self.store().transaction(|tx| {
            for job in &jobs {
                cancel_in(self, tx, id, job, reason, now)?;
            }
            Ok(())
        });
        match written {
            Ok(()) => self.wake(),
            Err(error) => ::log::error!("agent host: session {id}: cancelling failed: {error}"),
        }
    }

    /// Ends session `id`, whose `stop` was taken before its agent was launched: the `start` never
    /// reached an agent and is logged `cancelled`, the `stop` `accepted`, and the session ends
    /// `done`, `stopped`.
    pub(super) fn stopped_before_launch(&self, id: &str, start_log_id: i64, stop: &Job) {
        let settled = self.store().transaction(|tx| {
            super::log::settle_in(tx, start_log_id, LogOutcome::Cancelled)?;
            super::log::settle_in(tx, stop.log_id, LogOutcome::Accepted)
        });
        if let Err(error) = settled {
            // Not `crate::locks`: agent_host/host imports nothing of the app (ADR 0033).
            #[allow(clippy::disallowed_methods)]
            self.held_settlements
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(
                    id.to_owned(),
                    vec![
                        (start_log_id, LogOutcome::Cancelled),
                        (stop.log_id, LogOutcome::Accepted),
                    ],
                );
            ::log::error!("agent host: session {id}: the log could not be settled: {error}");
        }
        if let Err(error) = self.end(id, "done", Some("stopped")) {
            ::log::error!("agent host: session {id}: the end could not be written: {error}");
            if error.is_unavailable() {
                self.hold_error(id);
            }
        }
    }

    /// The worker of one lane of session `id`; it ends when the session ends.
    pub(super) async fn work(
        &self,
        id: &str,
        queue: &Queue,
        control: &Arc<dyn AgentControl>,
        priority: bool,
    ) {
        loop {
            let next = {
                let mut lanes = queue.lanes();
                let job = if priority {
                    lanes.priority.pop_front()
                } else {
                    lanes.waiting.pop_front()
                };
                match job {
                    Some(job) if priority => {
                        lanes.overtaken += 1;
                        lanes.priority_running = true;
                        lanes.stop_delivered |= job.call == Call::Stop;
                        let overtaken: Vec<Job> = lanes.waiting.drain(..).collect();
                        Some((job, overtaken, lanes.overtaken))
                    }
                    Some(job) => {
                        lanes.running = true;
                        Some((job, Vec::new(), lanes.overtaken))
                    }
                    None if lanes.closed => return,
                    None => None,
                }
            };
            let Some((job, overtaken, mark)) = next else {
                if priority {
                    queue.priority_ready.notified().await;
                } else {
                    queue.waiting_ready.notified().await;
                }
                continue;
            };
            let reason = if job.call == Call::Interrupt {
                "interrupted"
            } else {
                "sessionEnded"
            };
            self.cancel(id, overtaken, reason);
            let delivered = match &job.call {
                Call::Answer { request_id, text } => control.answer(request_id, text).await,
                Call::Instruct(text) => control.instruct(text).await,
                Call::Interrupt => control.interrupt().await,
                Call::Stop => control.stop().await,
            };
            let was_overtaken = {
                let mut lanes = queue.lanes();
                if !priority {
                    lanes.running = false;
                } else {
                    lanes.priority_running = false;
                }
                lanes.overtaken != mark || (lanes.stop_delivered && job.call != Call::Stop)
            };
            let outcome = match &delivered {
                Ok(()) => LogOutcome::Accepted,
                Err(_) => LogOutcome::DeliveryUncertain,
            };
            if let Err(error) = super::log::settle(self.store(), job.log_id, outcome) {
                ::log::error!("agent host: session {id}: the log could not be settled: {error}");
            }
            if let Err(error) = delivered {
                if was_overtaken {
                    ::log::warn!("agent host: session {id}: an overtaken call failed: {error}");
                } else {
                    ::log::error!(
                        "agent host: session {id}: the agent did not take a call: {error}"
                    );
                    self.fail_control(id, control).await;
                }
            }
        }
    }

    /// The agent did not take a call: the session ends `error`, `agentControlFailed`, and the
    /// agent is told to stop; nothing is retried.
    async fn fail_control(&self, id: &str, control: &Arc<dyn AgentControl>) {
        if let Err(error) = self.end(id, "error", Some("agentControlFailed")) {
            ::log::error!("agent host: session {id}: the end could not be written: {error}");
        }
        if let Err(error) = control.stop().await {
            ::log::warn!("agent host: session {id}: the agent could not be stopped: {error}");
        }
    }
}

#[cfg(test)]
#[path = "control_queue_tests.rs"]
mod tests;
