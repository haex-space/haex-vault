//! The sessions of the host (data-model.md, "Session" and "Events of a session"): a session is
//! created with its description as event 1, one task per session reads the lines of its agent and
//! turns each into an event, and the state changes are events as well. Every event is stored with
//! one sealed outbox row per accepted controller in one transaction; the outbox publishes it later
//! (`outbox.rs`), so neither the agent nor the store waits for the relay.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::agent::{AgentLauncher, AgentSession, Line, LineReader, Next, StartSpec};
use super::config::HostConfig;
use super::control_queue::{ControlQueues, Job};
use super::log::{self, LogOutcome};
use super::requests::{Asked, REQUEST_ID_MAX_BYTES};
use super::session_store::SessionRow;
use super::store::{Store, StoreError, Tx};
use crate::agent_host::protocol::clock::Clock;
use crate::agent_host::protocol::envelope::{Envelope, MessageType};
use crate::agent_host::protocol::limits::{
    BRANCH_MAX_BYTES, EVENT_VALIDITY_MS, STEP_TEXT_BYTES, TITLE_MAX_BYTES,
};
use crate::agent_host::protocol::seal::{PeerKey, Seal};

pub(crate) type HeldSettlements = HashMap<String, Vec<(i64, LogOutcome)>>;

#[path = "sessions_types.rs"]
mod sessions_types;

pub(crate) use sessions_types::fits_recovery_item;
pub use sessions_types::{shorten, NewSession, Origin};

pub(crate) struct EndCleanup<'a> {
    pub(crate) closed_reason: &'a str,
    pub(crate) jobs: &'a [Job],
    pub(crate) now: i64,
}

/// The sessions of one host. Cheap to clone: everything in it is shared.
#[derive(Clone)]
pub struct Sessions {
    store: Arc<Store>,
    seal: Arc<dyn Seal>,
    clock: Clock,
    config: HostConfig,
    /// Told after every commit that adds an outbox row.
    wake: Arc<Notify>,
    /// The control lanes of the sessions whose agent runs here.
    queues: Arc<ControlQueues>,
    /// The sessions whose agent was stopped because the store could not be written; each ends
    /// `error`, `storeUnavailable` once the tick's probe commits (`recovery.rs`).
    held_errors: Arc<Mutex<Vec<String>>>,
    /// Outcomes removed from a launch queue but not persisted because the store was unavailable.
    pub(crate) held_settlements: Arc<Mutex<HeldSettlements>>,
}

impl Sessions {
    pub fn new(
        store: Arc<Store>,
        seal: Arc<dyn Seal>,
        clock: Clock,
        config: HostConfig,
        wake: Arc<Notify>,
    ) -> Self {
        Self {
            store,
            seal,
            clock,
            config,
            wake,
            queues: Arc::new(ControlQueues::default()),
            held_errors: Arc::default(),
            held_settlements: Arc::default(),
        }
    }

    pub(crate) fn queues(&self) -> &ControlQueues {
        &self.queues
    }

    pub(crate) fn store(&self) -> &Store {
        &self.store
    }

    pub(crate) fn seal(&self) -> &dyn Seal {
        self.seal.as_ref()
    }

    pub(crate) fn now(&self) -> i64 {
        (self.clock)()
    }

    /// Tells the outbox that a commit added rows.
    pub(crate) fn wake(&self) {
        self.wake.notify_one();
    }

    pub(crate) fn config(&self) -> &HostConfig {
        &self.config
    }

    pub(crate) fn held_errors(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.held_errors
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Creates a session: its row, and `created` as event 1, in one transaction. Returns its id.
    pub fn create(&self, new: NewSession) -> Result<String, StoreError> {
        let now = (self.clock)();
        let id = uuid::Uuid::new_v4().to_string();
        let id = self.store.transaction(|tx| {
            self.create_in(tx, &id, &new, now)?;
            Ok(id.clone())
        })?;
        self.wake.notify_one();
        Ok(id)
    }

    /// The same inside a transaction of the caller (a `start` handler creates the session in the
    /// transaction that records the command).
    pub fn create_in(
        &self,
        tx: &Tx<'_>,
        id: &str,
        new: &NewSession,
        now: i64,
    ) -> Result<(), StoreError> {
        let (title, title_cut) = shorten(&new.title, TITLE_MAX_BYTES);
        let (branch, branch_cut) = match &new.branch {
            Some(branch) => {
                let (branch, cut) = shorten(branch, BRANCH_MAX_BYTES);
                (Some(branch), cut)
            }
            None => (None, false),
        };
        // The agent and project come from the host's own lists, but the bound costs nothing.
        let (agent, agent_cut) = shorten(&new.agent, TITLE_MAX_BYTES);
        let (project, project_cut) = shorten(&new.project, TITLE_MAX_BYTES);
        let truncated = title_cut || branch_cut || agent_cut || project_cut;
        tx.insert_session(&SessionRow {
            id: id.to_owned(),
            title: title.to_owned(),
            agent: agent.to_owned(),
            project: project.to_owned(),
            branch: branch.map(str::to_owned),
            origin: new.origin.as_str().to_owned(),
            level: new.level,
            state: "running".to_owned(),
            state_reason: None,
            parent_id: new.parent_id.clone(),
            created_at: now,
            ended_at: None,
        })?;
        let body = json!({
            "id": id,
            "title": title,
            "agent": agent,
            "project": project,
            "branch": branch,
            "origin": new.origin.as_str(),
            "level": new.level,
            "state": "running",
            "parentId": new.parent_id,
            "truncated": truncated,
        });
        self.append(tx, id, MessageType::Created, &body, now)?;
        Ok(())
    }

    /// Starts the agent of a session that a `start` command created, after that command was
    /// committed with the log row `log_id`. The lanes of the session are attached at once, so
    /// that commands arriving while the agent launches wait for it (`control_queue.rs`). A
    /// launcher that fails ends the session `error`, `startFailed`.
    pub(crate) fn launch(
        &self,
        id: String,
        spec: StartSpec,
        launcher: Arc<dyn AgentLauncher>,
        log_id: i64,
    ) {
        // A host that shuts down leaves the command row pending so recovery settles it as
        // delivery-uncertain.
        if self.queues().attach_with(&id, |_| ()).is_none() {
            return;
        }
        let sessions = self.clone();
        tokio::spawn(async move {
            // Invoke the launcher under the shutdown gate, unless a `stop` came first.
            let next = sessions
                .queues()
                .attached(&id, |queue| match queue.take_stop() {
                    Some(stop) => Err(stop),
                    None => Ok(launcher.start(spec)),
                });
            let starting = match next {
                None => return,
                Some(Err(stop)) => return sessions.stopped_before_launch(&id, log_id, &stop),
                Some(Ok(starting)) => starting,
            };
            let started = starting.await;
            match started {
                Ok(agent) => {
                    let sessions_for_start = sessions.clone();
                    let started_id = id.clone();
                    let _attached = sessions.queues().attached(
                        &id,
                        move |queue| {
                            if let Err(error) = log::settle(
                                &sessions_for_start.store,
                                log_id,
                                LogOutcome::Accepted,
                            ) {
                                ::log::error!(
                                    "agent host: session {started_id}: the log could not be settled: {error}"
                                );
                            }
                            sessions_for_start.spawn_attached(started_id, agent, queue)
                        },
                    );
                }
                Err(error) => {
                    let settled = sessions.queues().while_open(|| {
                        log::settle(&sessions.store, log_id, LogOutcome::DeliveryUncertain)
                    });
                    let Some(settled) = settled else {
                        return;
                    };
                    if let Err(error) = settled {
                        ::log::error!(
                            "agent host: session {id}: the log could not be settled: {error}"
                        );
                    }
                    ::log::error!("agent host: session {id} could not start: {error}");
                    if let Err(error) = sessions.end(&id, "error", Some("startFailed")) {
                        ::log::error!(
                            "agent host: session {id}: the end could not be written: {error}"
                        );
                        if error.is_unavailable() {
                            sessions.hold_error(&id);
                        }
                    }
                }
            }
        });
    }

    /// Starts the task that reads the agent of session `id` and the lanes that deliver commands
    /// to it. The task ends when the agent finishes or crashes, or when the store cannot be
    /// written.
    pub fn spawn(&self, id: String, agent: AgentSession) -> JoinHandle<()> {
        let sessions = self.clone();
        let start_id = id.clone();
        let attached = self.queues().attach_with(&id, move |queue| {
            sessions.spawn_attached(start_id, agent, queue)
        });
        attached.unwrap_or_else(|| tokio::spawn(async {}))
    }

    fn spawn_attached(
        &self,
        id: String,
        agent: AgentSession,
        queue: Arc<super::control_queue::Queue>,
    ) -> JoinHandle<()> {
        for priority in [false, true] {
            let sessions = self.clone();
            let worker_id = id.clone();
            let queue = Arc::clone(&queue);
            let control = Arc::clone(&agent.control);
            tokio::spawn(async move {
                sessions.work(&worker_id, &queue, &control, priority).await;
            });
        }
        let sessions = self.clone();
        tokio::spawn(async move { sessions.run(&id, agent).await })
    }

    async fn run(&self, id: &str, agent: AgentSession) {
        let mut reader = LineReader::new(agent.driver);
        loop {
            let done = match reader.next().await {
                Next::Line(Line::Copy { parent_session }) => {
                    self.record_copy(id, &parent_session).map(|()| false)
                }
                Next::Line(Line::Question {
                    request,
                    kind,
                    prompt,
                    options,
                }) => {
                    let asked = Asked {
                        request_id: &request,
                        kind,
                        prompt: &prompt,
                        options: &options,
                    };
                    self.record_request(id, &asked).map(|()| false)
                }
                Next::Line(line) => self.record_step(id, &line).map(|()| false),
                Next::Finished => {
                    let stopped = self
                        .queues
                        .get(id)
                        .is_some_and(|queue| queue.stop_delivered());
                    let reason = stopped.then_some("stopped");
                    self.end(id, "done", reason).map(|()| true)
                }
                Next::Crashed => self.end(id, "error", Some("crashed")).map(|()| true),
            };
            match done {
                Ok(false) => {}
                Ok(true) => return,
                Err(error) => {
                    // No event of a write that failed is published; a store that cannot be
                    // written ends the session once the tick's probe commits (FR-018).
                    ::log::error!("agent host: session {id} stopped, the store failed: {error}");
                    if error.is_unavailable() {
                        self.hold_error(id);
                    }
                    if let Err(error) = agent.control.stop().await {
                        ::log::error!("agent host: session {id} could not be stopped: {error}");
                    }
                    return;
                }
            }
        }
    }

    /// Opens the request the agent asked for. A request id that is too long, or one the session
    /// already has, makes no request: the line is kept as a raw step.
    fn record_request(&self, id: &str, asked: &Asked<'_>) -> Result<(), StoreError> {
        let now = (self.clock)();
        let opened = asked.request_id.len() <= REQUEST_ID_MAX_BYTES
            && self
                .store
                .transaction(|tx| self.open_request(tx, id, asked, now))?;
        if !opened {
            let line = Line::Question {
                request: asked.request_id.to_owned(),
                kind: asked.kind,
                prompt: asked.prompt.to_owned(),
                options: asked.options.to_vec(),
            };
            return self.record_step(id, &line);
        }
        self.wake.notify_one();
        Ok(())
    }

    pub(crate) fn record_step(&self, id: &str, line: &Line) -> Result<(), StoreError> {
        let (kind, text, cut_before) = match line {
            Line::Text { text } => ("text", text.clone(), false),
            Line::ToolCall { name, input } => ("toolCall", format!("{name}: {input}"), false),
            Line::ToolResult { name, text, bytes } => (
                "toolResult",
                format!("{name}: {text}"),
                *bytes > text.len() as u64,
            ),
            Line::Raw(raw) => ("raw", raw.clone(), false),
            // A question that cannot be a request is kept as a step, so that nothing is lost.
            Line::Question {
                request, prompt, ..
            } => ("raw", format!("question {request}: {prompt}"), false),
            Line::Finish | Line::Copy { .. } => return Ok(()),
        };
        let (shown, cut) = shorten(&text, STEP_TEXT_BYTES);
        // What the host cuts is stored whole and named; what the agent cut before is only marked.
        let mut output_id = cut.then(|| uuid::Uuid::new_v4().to_string());
        let mut body = json!({
            "kind": kind,
            "text": shown,
            "outputId": output_id,
            "truncated": cut || cut_before,
        });
        loop {
            if fits_recovery_item(MessageType::Step, &body)? {
                break;
            }
            let text = body["text"].as_str().unwrap_or_default();
            let mut shortened = text.to_owned();
            if shortened.pop().is_none() {
                return Err(StoreError::Corrupt("a step cannot fit the recovery cap"));
            }
            let id = output_id.get_or_insert_with(|| uuid::Uuid::new_v4().to_string());
            body["outputId"] = Value::String(id.clone());
            body["text"] = Value::String(shortened);
            body["truncated"] = Value::Bool(true);
        }
        let now = (self.clock)();
        self.store.transaction(|tx| {
            if let Some(output_id) = &output_id {
                tx.insert_output(id, output_id, "step", text.as_bytes())?;
            }
            self.append(tx, id, MessageType::Step, &body, now)?;
            Ok(())
        })?;
        self.wake.notify_one();
        Ok(())
    }

    /// Ends the session in a final state, in one transaction: the commands still waiting for the
    /// agent are cancelled, the open requests closed, and the row and the `state` event written.
    /// A session that has already ended stays as it is.
    pub(crate) fn end(
        &self,
        id: &str,
        state: &str,
        reason: Option<&str>,
    ) -> Result<(), StoreError> {
        let now = (self.clock)();
        let jobs = self.queues().detach(id);
        self.store.transaction(|tx| {
            self.end_in(
                tx,
                id,
                state,
                reason,
                EndCleanup {
                    closed_reason: "sessionEnded",
                    jobs: &jobs,
                    now,
                },
            )
        })?;
        self.queues().finish_detach(id);
        self.wake.notify_one();
        Ok(())
    }

    /// The same inside a transaction of the caller; open requests close with `closed_reason`.
    pub(crate) fn end_in(
        &self,
        tx: &Tx<'_>,
        id: &str,
        state: &str,
        reason: Option<&str>,
        cleanup: EndCleanup<'_>,
    ) -> Result<(), StoreError> {
        let Some(session) = tx.session(id)? else {
            return Err(StoreError::Corrupt("a session to end does not exist"));
        };
        if session.state == "done" || session.state == "error" {
            return Ok(());
        }
        self.cancel_queue_in(tx, id, cleanup.jobs, cleanup.now)?;
        self.close_requests(tx, id, cleanup.closed_reason, cleanup.now)?;
        tx.set_session_state(id, state, reason, Some(cleanup.now))?;
        self.append(
            tx,
            id,
            MessageType::State,
            &json!({ "state": state, "reason": reason }),
            cleanup.now,
        )?;
        Ok(())
    }

    /// Appends one event of the session with an outbox row for every accepted controller. The
    /// body is bounded by its builder; the number is given by the store.
    pub fn append(
        &self,
        tx: &Tx<'_>,
        session_id: &str,
        kind: MessageType,
        body: &Value,
        now: i64,
    ) -> Result<u64, StoreError> {
        let mut recipients: Vec<PeerKey> = self.config.controllers().copied().collect();
        recipients.sort();
        tx.append_event(
            session_id,
            kind.as_str(),
            body,
            now,
            &recipients,
            &mut |seq, to| {
                let event = Envelope::new(
                    Some(session_id),
                    seq,
                    kind,
                    now,
                    now.saturating_add(EVENT_VALIDITY_MS),
                    body.clone(),
                );
                let bytes = event.to_bytes().map_err(|e| e.to_string())?;
                self.seal.seal(to, &bytes, now).map_err(|e| e.to_string())
            },
        )
    }
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
