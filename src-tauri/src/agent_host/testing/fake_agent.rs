//! A scripted agent for tests (contracts/seams.md, "Fake agent script"): it produces the lines of
//! the host line format, waits for an answer where the script asks, and holds at a `pause` until
//! the test releases it, so a test can keep a session at "a question is open" while it moves the
//! clock. It runs no process and touches no file.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::json;
use tokio::sync::{mpsc, Notify};

use crate::agent_host::host::agent::{
    AgentControl, AgentDriver, AgentError, AgentLauncher, AgentSession, StartError, StartSpec,
};

/// A text of exactly `bytes` bytes, for results of the size the host has to cut.
pub(crate) fn big_text(bytes: usize) -> String {
    "0123456789abcdef".chars().cycle().take(bytes).collect()
}

#[derive(Debug, Clone)]
enum Step {
    Text(String),
    ToolCall(String, String),
    ToolResult(String, String),
    Ask(String, String),
    Pause(String),
    Malformed,
    CopyOf(String),
    Finish,
    Crash,
}

/// What an agent does, in order. A script that ends without `finish` is a crash, like `crash`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Script {
    steps: Vec<Step>,
}

impl Script {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn step(mut self, step: Step) -> Self {
        self.steps.push(step);
        self
    }

    pub(crate) fn text(self, text: &str) -> Self {
        self.step(Step::Text(text.to_owned()))
    }

    pub(crate) fn tool_call(self, name: &str, input: &str) -> Self {
        self.step(Step::ToolCall(name.to_owned(), input.to_owned()))
    }

    pub(crate) fn tool_result(self, name: &str, text: impl Into<String>) -> Self {
        self.step(Step::ToolResult(name.to_owned(), text.into()))
    }

    /// Asks a question and waits for an answer to `request`.
    pub(crate) fn ask(self, request: &str, prompt: &str) -> Self {
        self.step(Step::Ask(request.to_owned(), prompt.to_owned()))
    }

    /// Holds here until the test calls [`FakeAgentHandle::release`] with the same point.
    pub(crate) fn pause(self, point: &str) -> Self {
        self.step(Step::Pause(point.to_owned()))
    }

    pub(crate) fn malformed_line(self) -> Self {
        self.step(Step::Malformed)
    }

    pub(crate) fn copy_of(self, parent_session: &str) -> Self {
        self.step(Step::CopyOf(parent_session.to_owned()))
    }

    pub(crate) fn finish(self) -> Self {
        self.step(Step::Finish)
    }

    pub(crate) fn crash(self) -> Self {
        self.step(Step::Crash)
    }
}

/// What the host said to the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ControlCall {
    Answer { request: String, text: String },
    Instruct(String),
    Interrupt,
    Stop,
}

#[derive(Default)]
struct Shared {
    calls: Vec<ControlCall>,
    asked: HashSet<String>,
    answers: HashMap<String, String>,
    released: HashSet<String>,
    stopped: bool,
}

struct Inner {
    state: Mutex<Shared>,
    wake: Notify,
}

impl Inner {
    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Waits until `ready` is true of the shared state; wakes on every change.
    async fn wait_for(&self, ready: impl Fn(&Shared) -> bool) {
        loop {
            let woken = self.wake.notified();
            tokio::pin!(woken);
            woken.as_mut().enable();
            if ready(&self.lock()) {
                return;
            }
            woken.await;
        }
    }
}

/// The test's hold on one running fake agent.
#[derive(Clone)]
pub(crate) struct FakeAgentHandle {
    inner: Arc<Inner>,
}

impl FakeAgentHandle {
    /// Lets the agent go on from the `pause` named `point`.
    pub(crate) fn release(&self, point: &str) {
        self.inner.lock().released.insert(point.to_owned());
        self.inner.wake.notify_waiters();
    }

    /// Everything the host said to the agent, in order.
    pub(crate) fn calls(&self) -> Vec<ControlCall> {
        self.inner.lock().calls.clone()
    }
}

struct FakeDriver {
    lines: mpsc::UnboundedReceiver<String>,
}

#[async_trait]
impl AgentDriver for FakeDriver {
    async fn next_line(&mut self) -> Option<String> {
        // A channel read keeps what was sent when it is cancelled.
        self.lines.recv().await
    }
}

struct FakeControl {
    inner: Arc<Inner>,
}

#[async_trait]
impl AgentControl for FakeControl {
    async fn answer(&self, request_id: &str, text: &str) -> Result<(), AgentError> {
        let mut state = self.inner.lock();
        if state.stopped
            || !state.asked.contains(request_id)
            || state.answers.contains_key(request_id)
        {
            return Err(AgentError::Failed(format!("no open question {request_id}")));
        }
        state.calls.push(ControlCall::Answer {
            request: request_id.to_owned(),
            text: text.to_owned(),
        });
        state.answers.insert(request_id.to_owned(), text.to_owned());
        drop(state);
        self.inner.wake.notify_waiters();
        Ok(())
    }

    async fn instruct(&self, text: &str) -> Result<(), AgentError> {
        self.inner
            .lock()
            .calls
            .push(ControlCall::Instruct(text.to_owned()));
        Ok(())
    }

    async fn interrupt(&self) -> Result<(), AgentError> {
        self.inner.lock().calls.push(ControlCall::Interrupt);
        Ok(())
    }

    /// Ends the agent, which says `finish` as a real adapter does after a stop.
    async fn stop(&self) -> Result<(), AgentError> {
        let mut state = self.inner.lock();
        state.calls.push(ControlCall::Stop);
        state.stopped = true;
        drop(state);
        self.inner.wake.notify_waiters();
        Ok(())
    }
}

async fn run(script: Script, inner: Arc<Inner>, out: mpsc::UnboundedSender<String>) {
    let send = |value: serde_json::Value| {
        let _ = out.send(value.to_string());
    };
    for step in script.steps {
        if inner.lock().stopped {
            break;
        }
        match step {
            Step::Text(text) => send(json!({"t": "text", "text": text})),
            Step::ToolCall(name, input) => {
                send(json!({"t": "toolCall", "name": name, "input": input}));
            }
            Step::ToolResult(name, text) => {
                let bytes = text.len();
                send(json!({"t": "toolResult", "name": name, "text": text, "bytes": bytes}));
            }
            Step::Ask(request, prompt) => {
                inner.lock().asked.insert(request.clone());
                send(json!({
                    "t": "question", "request": request, "kind": "question",
                    "prompt": prompt, "options": []
                }));
                inner
                    .wait_for(|s| s.answers.contains_key(&request) || s.stopped)
                    .await;
            }
            Step::Pause(point) => {
                inner
                    .wait_for(|s| s.released.contains(&point) || s.stopped)
                    .await;
            }
            Step::Malformed => {
                let _ = out.send("this is not {json".to_owned());
            }
            Step::CopyOf(parent) => send(json!({"t": "copy", "parentSession": parent})),
            Step::Finish => {
                send(json!({"t": "finish"}));
                return;
            }
            Step::Crash => return,
        }
    }
    if inner.lock().stopped {
        send(json!({"t": "finish"}));
    }
}

/// Starts one scripted agent for each `start`, taking the scripts in the order they were given.
pub(crate) struct FakeLauncher {
    scripts: Mutex<VecDeque<Script>>,
    started: Mutex<Vec<(StartSpec, FakeAgentHandle)>>,
}

impl FakeLauncher {
    pub(crate) fn new(scripts: impl IntoIterator<Item = Script>) -> Self {
        Self {
            scripts: Mutex::new(scripts.into_iter().collect()),
            started: Mutex::new(Vec::new()),
        }
    }

    /// What each started agent was started with, in order.
    pub(crate) fn specs(&self) -> Vec<StartSpec> {
        self.started
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|(spec, _)| spec.clone())
            .collect()
    }

    /// The handle of the `index`-th agent that was started.
    pub(crate) fn agent(&self, index: usize) -> FakeAgentHandle {
        self.started
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[index]
            .1
            .clone()
    }
}

#[async_trait]
impl AgentLauncher for FakeLauncher {
    async fn start(&self, spec: StartSpec) -> Result<AgentSession, StartError> {
        let script = self
            .scripts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop_front()
            .ok_or_else(|| StartError::Failed("the fake launcher has no script left".to_owned()))?;
        let inner = Arc::new(Inner {
            state: Mutex::new(Shared::default()),
            wake: Notify::new(),
        });
        let (out, lines) = mpsc::unbounded_channel();
        tokio::spawn(run(script, Arc::clone(&inner), out));
        self.started
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((
                spec,
                FakeAgentHandle {
                    inner: Arc::clone(&inner),
                },
            ));
        Ok(AgentSession {
            driver: Box::new(FakeDriver { lines }),
            control: Arc::new(FakeControl { inner }),
        })
    }
}

#[cfg(test)]
#[path = "fake_agent_tests.rs"]
mod tests;
