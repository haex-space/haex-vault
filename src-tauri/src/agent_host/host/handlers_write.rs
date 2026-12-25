//! The commands that change something (contracts/protocol.md): `start`, `answer`, `instruction`,
//! `interrupt` and `stop`. Each handler writes its effect on the host in the transaction of the
//! command; what has to reach the agent runs after the commit, through the control lanes of the
//! session (`control_queue.rs`).

use std::sync::Arc;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::json;

use super::agent::{AgentLauncher, StartSpec};
use super::commands::{AfterCommit, Call, Handler, Intake, Reply};
use super::control_queue::{self, Job};
use super::sessions::{NewSession, Origin, Sessions};
use super::store::{StoreError, Tx};
use crate::agent_host::protocol::envelope::{Command, MessageType, Reason};
use crate::agent_host::protocol::limits::CONTROL_QUEUE_LEN;

/// The control level of a session started by a `start` command (FR-011).
const START_LEVEL: u8 = 1;

/// A control reservation that is released if the database transaction returns before commit.
struct QueueReservation {
    queue: Arc<control_queue::Queue>,
    call: control_queue::Call,
    active: bool,
}

impl QueueReservation {
    fn into_queue(mut self) -> Arc<control_queue::Queue> {
        self.active = false;
        Arc::clone(&self.queue)
    }
}

impl Drop for QueueReservation {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        match &self.call {
            control_queue::Call::Stop => self.queue.release_stop_reservation(),
            control_queue::Call::Interrupt => self.queue.release_interrupt_reservation(),
            _ => {}
        }
    }
}

/// Registers `start`, `answer`, `instruction`, `interrupt` and `stop` in the intake.
pub fn register(intake: &mut Intake, sessions: Sessions, launcher: Arc<dyn AgentLauncher>) {
    intake.register(
        MessageType::Start,
        Arc::new(StartHandler {
            sessions: sessions.clone(),
            launcher,
        }),
    );
    let control = Arc::new(ControlHandler { sessions });
    for kind in [
        MessageType::Answer,
        MessageType::Instruction,
        MessageType::Interrupt,
        MessageType::Stop,
    ] {
        intake.register(kind, Arc::clone(&control) as Arc<dyn Handler>);
    }
}

struct StartHandler {
    sessions: Sessions,
    launcher: Arc<dyn AgentLauncher>,
}

impl Handler for StartHandler {
    fn handle(&self, tx: &Tx<'_>, call: &Call<'_>) -> Result<Reply, StoreError> {
        let (Command::Start(body), None) = (call.command, call.session) else {
            return Ok(Reply::Refused(Reason::Malformed));
        };
        let config = self.sessions.config();
        let Some(project_dir) = config.project_dir(&body.project) else {
            return Ok(Reply::Refused(Reason::UnknownProject));
        };
        if !config.knows_agent(&body.agent) {
            return Ok(Reply::Refused(Reason::UnknownAgent));
        }
        let limit = u64::try_from(config.max_parallel_sessions()).unwrap_or(u64::MAX);
        if tx.active_sessions()? >= limit {
            return Ok(Reply::Refused(Reason::LimitReached));
        }
        let id = uuid::Uuid::new_v4().to_string();
        let new = NewSession {
            title: body.prompt.clone(),
            agent: body.agent.clone(),
            project: body.project.clone(),
            branch: None,
            origin: Origin::Host,
            level: START_LEVEL,
            parent_id: None,
        };
        self.sessions.create_in(tx, &id, &new, call.now_ms)?;
        // Only what the host resolved goes to the launcher, never a path from the command.
        let spec = StartSpec {
            project_dir: project_dir.to_path_buf(),
            agent: body.agent.clone(),
            prompt: body.prompt.clone(),
            worktree: body.worktree,
        };
        let sessions = self.sessions.clone();
        let launcher = Arc::clone(&self.launcher);
        let data = json!({ "session": id });
        Ok(Reply::Pending(
            Some(data),
            AfterCommit::new(move |log_id| {
                sessions.wake();
                sessions.launch(id, spec, launcher, log_id);
            }),
        ))
    }
}

struct ControlHandler {
    sessions: Sessions,
}

impl Handler for ControlHandler {
    fn handle(&self, tx: &Tx<'_>, call: &Call<'_>) -> Result<Reply, StoreError> {
        let Some(id) = call.session else {
            return Ok(Reply::Refused(Reason::Malformed));
        };
        if tx.session(id)?.is_none() {
            return Ok(Reply::Refused(Reason::UnknownSession));
        }
        // A session whose agent does not run here, that has ended or was told to stop takes no
        // more of these commands.
        let Some(queue) = self
            .sessions
            .queues()
            .get(id)
            .filter(|queue| queue.takes_commands())
        else {
            return Ok(Reply::Refused(Reason::NotOpen));
        };
        // Who gives the input, as its events name the sender.
        let by = URL_SAFE_NO_PAD.encode(call.sender.0);
        if let Command::Instruction(body) = call.command {
            if body.basis > tx.latest_seq(id)? {
                return Ok(Reply::Refused(Reason::RangeBeyondLatest));
            }
            // Someone else gave input after what the sender knew (contracts/protocol.md,
            // "Outdated instructions").
            if let Some(since) = tx.first_input_after(id, body.basis, &by)? {
                return Ok(Reply::RefusedWith(
                    Reason::Outdated,
                    json!({ "since": since }),
                ));
            }
        }
        let stopping = matches!(call.command, Command::Stop);
        let interrupting = matches!(call.command, Command::Interrupt);
        let reservation = if stopping {
            if !queue.reserve_stop() {
                return Ok(Reply::Refused(Reason::NotOpen));
            }
            Some(QueueReservation {
                queue: Arc::clone(&queue),
                call: control_queue::Call::Stop,
                active: true,
            })
        } else if interrupting {
            if !queue.reserve_interrupt(CONTROL_QUEUE_LEN) {
                return Ok(Reply::Refused(Reason::LimitReached));
            }
            Some(QueueReservation {
                queue: Arc::clone(&queue),
                call: control_queue::Call::Interrupt,
                active: true,
            })
        } else {
            None
        };
        let queued = matches!(call.command, Command::Answer(_) | Command::Instruction(_));
        if queued && queue.pending() >= CONTROL_QUEUE_LEN {
            return Ok(Reply::Refused(Reason::LimitReached));
        }
        let control_call = match call.command {
            Command::Answer(body) => {
                if let Err(reason) = self.sessions.answer_request(
                    tx,
                    id,
                    &body.request_id,
                    &call.sender,
                    call.now_ms,
                )? {
                    return Ok(Reply::Refused(reason));
                }
                control_queue::Call::Answer {
                    request_id: body.request_id.clone(),
                    text: body.text.clone(),
                }
            }
            Command::Instruction(body) => {
                self.sessions
                    .append_input(tx, id, &by, "instruction", &body.text, call.now_ms)?;
                control_queue::Call::Instruct(body.text.clone())
            }
            Command::Interrupt => {
                // Its input comes before the closed events of the requests it closes.
                self.sessions
                    .append_input(tx, id, &by, "interrupt", "", call.now_ms)?;
                self.sessions
                    .close_requests(tx, id, "interrupted", call.now_ms)?;
                self.sessions
                    .change_state(tx, id, "waiting", "running", call.now_ms)?;
                control_queue::Call::Interrupt
            }
            Command::Stop => control_queue::Call::Stop,
            _ => return Ok(Reply::Refused(Reason::Malformed)),
        };
        let rollback_queue = reservation.map(QueueReservation::into_queue);
        let sessions = self.sessions.clone();
        let id = id.to_owned();
        let after = move |log_id| {
            sessions.wake();
            sessions.deliver(
                &id,
                Job {
                    log_id,
                    call: control_call,
                },
            );
        };
        let after = if stopping {
            let queue = rollback_queue.expect("stop reservation");
            AfterCommit::with_rollback(after, move || queue.release_stop_reservation())
        } else if interrupting {
            let queue = rollback_queue.expect("interrupt reservation");
            AfterCommit::with_rollback(after, move || queue.release_interrupt_reservation())
        } else {
            AfterCommit::new(after)
        };
        Ok(Reply::Pending(None, after))
    }
}

#[cfg(test)]
#[path = "handlers_write_tests.rs"]
pub(super) mod tests;
