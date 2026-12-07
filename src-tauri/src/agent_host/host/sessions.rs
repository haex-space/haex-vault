//! The sessions of the host (data-model.md, "Session" and "Events of a session"): a session is
//! created with its description as event 1, one task per session reads the lines of its agent and
//! turns each into an event, and the state changes are events as well. Every event is stored with
//! one sealed outbox row per accepted controller in one transaction; the outbox publishes it later
//! (`outbox.rs`), so neither the agent nor the store waits for the relay.

use std::sync::Arc;

use serde_json::{json, Value};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::agent::{AgentSession, Line, LineReader, Next};
use super::config::HostConfig;
use super::session_store::SessionRow;
use super::store::{Store, StoreError, Tx};
use crate::agent_host::protocol::clock::Clock;
use crate::agent_host::protocol::envelope::{Envelope, MessageType};
use crate::agent_host::protocol::limits::{
    BRANCH_MAX_BYTES, EVENT_VALIDITY_MS, MAX_RECOVERY_ITEM_BYTES, STEP_TEXT_BYTES, TITLE_MAX_BYTES,
};
use crate::agent_host::protocol::seal::{PeerKey, Seal};

/// Where a session was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// By a `start` command at this host.
    Host,
    Vscode,
    Cli,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Vscode => "vscode",
            Self::Cli => "cli",
        }
    }
}

/// What the host knows when it creates a session; the id and the time are given by the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSession {
    pub title: String,
    pub agent: String,
    pub project: String,
    pub branch: Option<String>,
    pub origin: Origin,
    /// 1 to 3 (FR-011).
    pub level: u8,
    /// Set for a copy of another session.
    pub parent_id: Option<String>,
}

/// The longest prefix of `text` of at most `max` bytes that ends at a character boundary, and
/// whether something was cut off.
pub fn shorten(text: &str, max: usize) -> (&str, bool) {
    if text.len() <= max {
        return (text, false);
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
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
        }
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

    /// Starts the task that reads the agent of session `id`. It ends when the agent finishes or
    /// crashes, or when the store cannot be written.
    pub fn spawn(&self, id: String, agent: AgentSession) -> JoinHandle<()> {
        let sessions = self.clone();
        tokio::spawn(async move { sessions.run(&id, agent).await })
    }

    async fn run(&self, id: &str, agent: AgentSession) {
        let mut reader = LineReader::new(agent.driver);
        loop {
            let done = match reader.next().await {
                // The copy line is metadata, not a step (T043).
                Next::Line(Line::Copy { .. }) => Ok(false),
                Next::Line(line) => self.record_step(id, &line).map(|()| false),
                Next::Finished => self.end(id, "done", None).map(|()| true),
                Next::Crashed => self.end(id, "error", Some("crashed")).map(|()| true),
            };
            match done {
                Ok(false) => {}
                Ok(true) => return,
                Err(error) => {
                    // The held error transition of FR-018 is a later slice (T051): for now the
                    // agent is stopped and the session task ends with the error in the log.
                    ::log::error!("agent host: session {id} stopped, the store failed: {error}");
                    if let Err(error) = agent.control.stop().await {
                        ::log::error!("agent host: session {id} could not be stopped: {error}");
                    }
                    return;
                }
            }
        }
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
            // Questions are the requests of a later slice (T037); until then one is kept as a
            // step, so that nothing the agent says is lost.
            Line::Question {
                request, prompt, ..
            } => ("raw", format!("question {request}: {prompt}"), false),
            Line::Finish | Line::Copy { .. } => return Ok(()),
        };
        let (shown, cut) = shorten(&text, STEP_TEXT_BYTES);
        let mut body = json!({
            "kind": kind,
            "text": shown,
            "outputId": Value::Null,
            "truncated": cut || cut_before,
        });
        loop {
            let item = json!({
                "seq": u64::MAX,
                "type": "step",
                "body": body.clone(),
                "createdAt": i64::MAX,
            });
            if serde_json::to_vec(&item)?.len() <= MAX_RECOVERY_ITEM_BYTES {
                break;
            }
            let text = body["text"].as_str().unwrap_or_default();
            let mut shortened = text.to_owned();
            if shortened.pop().is_none() {
                return Err(StoreError::Corrupt("a step cannot fit the recovery cap"));
            }
            body["text"] = Value::String(shortened);
            body["truncated"] = Value::Bool(true);
        }
        let now = (self.clock)();
        self.store.transaction(|tx| {
            self.append(tx, id, MessageType::Step, &body, now)?;
            Ok(())
        })?;
        self.wake.notify_one();
        Ok(())
    }

    /// Ends the session in a final state: the row and the `state` event in one transaction.
    fn end(&self, id: &str, state: &str, reason: Option<&str>) -> Result<(), StoreError> {
        let now = (self.clock)();
        self.store.transaction(|tx| {
            tx.set_session_state(id, state, reason, Some(now))?;
            self.append(
                tx,
                id,
                MessageType::State,
                &json!({ "state": state, "reason": reason }),
                now,
            )?;
            Ok(())
        })?;
        self.wake.notify_one();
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
