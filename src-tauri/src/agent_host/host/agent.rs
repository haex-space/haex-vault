//! The agent seam of the host (contracts/seams.md): how the host starts an agent, reads what it
//! does and passes on what the person says. The adapters for real agents are step 2; the core and
//! its tests only know these traits and the host line format.

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;

/// What the host passes to a launcher. `project_dir` is resolved by the host from its project
/// map, never taken from a command (research R9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartSpec {
    pub project_dir: PathBuf,
    pub agent: String,
    pub prompt: String,
    pub worktree: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartError {
    #[error("the agent could not be started: {0}")]
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgentError {
    #[error("the agent did not take the call: {0}")]
    Failed(String),
    /// `answer` only: the question was answered at the machine first (spec FR-012a).
    #[error("the question was answered at the machine")]
    AlreadyAnswered,
}

/// The output of one agent, one line at a time.
#[async_trait]
pub trait AgentDriver: Send {
    /// The next line, or `None` when the agent has ended. Cancelling a read keeps the complete
    /// lines the agent already wrote.
    async fn next_line(&mut self) -> Option<String>;
}

/// What the host says to one agent. A cloneable handle whose writer is independent of the pending
/// read of the output, so an answer can be delivered while `next_line` waits.
#[async_trait]
pub trait AgentControl: Send + Sync {
    async fn answer(&self, request_id: &str, text: &str) -> Result<(), AgentError>;
    async fn instruct(&self, text: &str) -> Result<(), AgentError>;
    async fn interrupt(&self) -> Result<(), AgentError>;
    async fn stop(&self) -> Result<(), AgentError>;
}

/// A running agent: its output and the handle to speak to it.
pub struct AgentSession {
    pub driver: Box<dyn AgentDriver>,
    pub control: Arc<dyn AgentControl>,
}

#[async_trait]
pub trait AgentLauncher: Send + Sync {
    async fn start(&self, spec: StartSpec) -> Result<AgentSession, StartError>;
}

/// What a request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RequestKind {
    Question,
    Approval,
}

/// One line of the host line format, version 1 (contracts/seams.md). Adapters translate a vendor's
/// stream into it; the host reads only this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    Text {
        text: String,
    },
    ToolCall {
        name: String,
        input: String,
    },
    ToolResult {
        name: String,
        text: String,
        /// The size of the whole result in bytes, which the `text` may be shortened from.
        bytes: u64,
    },
    Question {
        request: String,
        kind: RequestKind,
        prompt: String,
        options: Vec<String>,
    },
    Finish,
    /// Host metadata, not a step: the session is a copy of `parent_session`.
    Copy {
        parent_session: String,
    },
    /// The person answered `request` at the machine (amendment 2026-12-22).
    Answered {
        request: String,
    },
    /// The person typed `text` at the machine, outside a question (amendment 2026-12-22).
    Input {
        text: String,
    },
    /// A line that is not part of the format; kept as it came and recorded as a `raw` step.
    Raw(String),
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
enum Wire {
    Text {
        text: String,
    },
    ToolCall {
        name: String,
        input: String,
    },
    ToolResult {
        name: String,
        text: String,
        #[serde(default)]
        bytes: Option<u64>,
    },
    Question {
        request: String,
        kind: RequestKind,
        prompt: String,
        #[serde(default)]
        options: Vec<String>,
    },
    Finish,
    #[serde(rename_all = "camelCase")]
    Copy {
        parent_session: String,
    },
    Answered {
        request: String,
    },
    Input {
        text: String,
    },
}

/// Reads one line. A line that does not parse, or does not match the format, is `Raw`: the session
/// goes on.
pub fn parse_line(line: &str) -> Line {
    match serde_json::from_str::<Wire>(line) {
        Ok(Wire::Text { text }) => Line::Text { text },
        Ok(Wire::ToolCall { name, input }) => Line::ToolCall { name, input },
        Ok(Wire::ToolResult { name, text, bytes }) => {
            let bytes = bytes.unwrap_or(text.len() as u64);
            Line::ToolResult { name, text, bytes }
        }
        Ok(Wire::Question {
            request,
            kind,
            prompt,
            options,
        }) => Line::Question {
            request,
            kind,
            prompt,
            options,
        },
        Ok(Wire::Finish) => Line::Finish,
        Ok(Wire::Copy { parent_session }) => Line::Copy { parent_session },
        Ok(Wire::Answered { request }) => Line::Answered { request },
        Ok(Wire::Input { text }) => Line::Input { text },
        Err(_) => Line::Raw(line.to_owned()),
    }
}

/// What the host learns from the next read of an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    Line(Line),
    /// The agent said `finish`.
    Finished,
    /// The output ended without `finish`: the agent crashed (reason `crashed`).
    Crashed,
}

/// Turns the lines of a driver into [`Next`], and an end of lines without `finish` into a crash.
pub struct LineReader {
    driver: Box<dyn AgentDriver>,
    ended: Option<Next>,
}

impl LineReader {
    pub fn new(driver: Box<dyn AgentDriver>) -> Self {
        Self {
            driver,
            ended: None,
        }
    }

    /// The next thing the agent did. After `Finished` or `Crashed` it keeps answering the same.
    pub async fn next(&mut self) -> Next {
        if let Some(ended) = &self.ended {
            return ended.clone();
        }
        let next = match self.driver.next_line().await {
            None => Next::Crashed,
            Some(text) => match parse_line(&text) {
                Line::Finish => Next::Finished,
                line => return Next::Line(line),
            },
        };
        self.ended = Some(next.clone());
        next
    }
}

#[cfg(test)]
#[path = "agent_tests.rs"]
mod tests;
