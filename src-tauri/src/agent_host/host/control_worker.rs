//! The worker of a control lane (contracts/protocol.md, "Delivery to the agent"): it takes the
//! next command of its lane to the agent, settles the command's log row by what the call returned,
//! and ends the session `agentControlFailed` when the agent did not take a call. An `answer` the
//! agent refuses because the question was answered at the machine is `cancelled` instead
//! (amendment 2026-12-22).

use std::sync::Arc;

use super::{Call, Job, Queue};
use crate::agent_host::host::agent::{AgentControl, AgentError};
use crate::agent_host::host::log::{self, LogOutcome};
use crate::agent_host::host::sessions::Sessions;

impl Sessions {
    /// The worker of one lane of session `id`; it ends when the session ends.
    pub(crate) async fn work(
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
                        lanes.running_answer = match &job.call {
                            Call::Answer { request_id, .. } => Some(request_id.clone()),
                            _ => None,
                        };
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
                    lanes.running_answer = None;
                } else {
                    lanes.priority_running = false;
                }
                lanes.overtaken != mark || (lanes.stop_delivered && job.call != Call::Stop)
            };
            let settled = match (&delivered, &job.call) {
                // The question was answered at the machine first: the answer never counted.
                (Err(AgentError::AlreadyAnswered), Call::Answer { request_id, .. }) => {
                    self.refused_as_answered(id, job.log_id, request_id)
                }
                (Ok(()), _) => log::settle(self.store(), job.log_id, LogOutcome::Accepted),
                (Err(_), _) => log::settle(self.store(), job.log_id, LogOutcome::DeliveryUncertain),
            };
            if let Err(error) = settled {
                ::log::error!("agent host: session {id}: the log could not be settled: {error}");
            }
            let failed = match delivered {
                Err(AgentError::AlreadyAnswered) if matches!(job.call, Call::Answer { .. }) => None,
                Err(error) => Some(error),
                Ok(()) => None,
            };
            if let Some(error) = failed {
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
