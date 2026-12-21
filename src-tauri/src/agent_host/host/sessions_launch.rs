//! Starting sessions while honoring control commands accepted during launch.

use std::sync::Arc;

use super::Sessions;
use super::super::agent::{AgentLauncher, AgentSession, StartSpec};
use super::super::control_queue::{self, Job, Queue};
use super::super::log::{self, LogOutcome};
use tokio::task::JoinHandle;

impl Sessions {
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
            enum LaunchAttempt<F> {
                Closed,
                Wait(Arc<Queue>),
                Start(F),
                Stop(Job),
            }
            let mut spec = Some(spec);
            // A stop reservation covers the interval from entering its transaction through the
            // after-commit callback. The launcher decides while holding the same queue lock.
            let starting = loop {
                let attempt = sessions.queues().attached(&id, |queue| {
                    match queue.launch_decision() {
                        control_queue::LaunchDecision::Closed => LaunchAttempt::Closed,
                        control_queue::LaunchDecision::Wait => {
                            LaunchAttempt::Wait(queue)
                        }
                        control_queue::LaunchDecision::Stop(stop) => {
                            LaunchAttempt::Stop(stop)
                        }
                        control_queue::LaunchDecision::Start => {
                            LaunchAttempt::Start(launcher.start(
                                spec.take().expect("launch starts once"),
                            ))
                        }
                    }
                });
                match attempt {
                    None | Some(LaunchAttempt::Closed) => return,
                    Some(LaunchAttempt::Wait(queue)) => queue.wait_for_launch_decision().await,
                    Some(LaunchAttempt::Stop(stop)) => {
                        return sessions.stopped_before_launch(&id, log_id, &stop);
                    }
                    Some(LaunchAttempt::Start(starting)) => break starting,
                }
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
    pub(super) fn spawn(&self, id: String, agent: AgentSession) -> JoinHandle<()> {
        let sessions = self.clone();
        let start_id = id.clone();
        let attached = self.queues().attach_with(&id, move |queue| {
            sessions.spawn_attached(start_id, agent, queue)
        });
        attached.unwrap_or_else(|| tokio::spawn(async {}))
    }

}
