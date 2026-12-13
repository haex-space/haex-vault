//! The checks only the window can run (spec 111 R6): playing and seeking a video, drawing a PDF,
//! reading ranges with `fetch`. The backend asks the window by the event `selftest://window-checks`
//! and takes the steps back through the command `selftest_window_steps`; a window that does not
//! answer in time is a failed check that says where it stopped.
//!
//! The window is asked once for all steps of a run. Each check of the suite `window` reads its own
//! step from that answer, so the runner still records one row per check.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{oneshot, OnceCell};
use ts_rs::TS;

use super::suite::{Check, Outcome, Progress, Suite};
use crate::error::{HaexError, Result};

/// The files the window plays and draws: name, bytes, media type (`src-tauri/tests/fixtures/files`).
/// The CI's platform probe serves the same files.
pub const FIXTURES: [(&str, &[u8], &str); 3] = [
    (
        "video",
        include_bytes!("../../tests/fixtures/files/film.mp4"),
        "video/mp4",
    ),
    (
        "audio",
        include_bytes!("../../tests/fixtures/files/ton.mp3"),
        "audio/mpeg",
    ),
    (
        "pdf",
        include_bytes!("../../tests/fixtures/files/brief.pdf"),
        "application/pdf",
    ),
];

/// The tab under which the media server holds the files of a run.
pub const MEDIA_TAB: &str = "self-test";

/// The answers of the window for the run of this process.
pub static INBOX: std::sync::LazyLock<Arc<WindowInbox>> =
    std::sync::LazyLock::new(|| Arc::new(WindowInbox::default()));

/// How long the window has to answer.
pub const ANSWER_WAIT: Duration = Duration::from_secs(60);

/// The step the window reports for one of its checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct WindowStep {
    pub name: String,
    pub ok: bool,
    pub detail: Option<String>,
}

/// The media files the window plays, as URLs on the media server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct WindowMedia {
    pub video: String,
    pub audio: String,
    pub pdf: String,
}

/// What the window is asked: the steps to run (by the names of `platformProbeMedia.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct WindowRequest {
    pub run_id: String,
    pub checks: Vec<String>,
    pub media: WindowMedia,
}

/// Sends the request to the window.
pub type Ask = Arc<dyn Fn(WindowRequest) + Send + Sync>;

/// The answers the window gives, by run id.
#[derive(Default)]
pub struct WindowInbox {
    waiting: Mutex<HashMap<String, oneshot::Sender<Vec<WindowStep>>>>,
}

impl WindowInbox {
    fn waiting(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<String, oneshot::Sender<Vec<WindowStep>>>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts waiting for the answer of `run_id`.
    pub fn expect(&self, run_id: &str) -> oneshot::Receiver<Vec<WindowStep>> {
        let (sender, receiver) = oneshot::channel();
        self.waiting().insert(run_id.to_owned(), sender);
        receiver
    }

    /// Stops waiting for `run_id`; a later answer is refused.
    pub fn forget(&self, run_id: &str) {
        self.waiting().remove(run_id);
    }

    /// Hands the steps to the run that waits for them; refused when none does.
    pub fn deliver(&self, run_id: &str, steps: Vec<WindowStep>) -> Result<()> {
        let delivered = self
            .waiting()
            .remove(run_id)
            .is_some_and(|sender| sender.send(steps).is_ok());
        if delivered {
            Ok(())
        } else {
            Err(HaexError::InvalidInput {
                reason: format!("no run waits for window steps of {run_id}"),
            })
        }
    }
}

type Answer = std::result::Result<HashMap<String, WindowStep>, String>;

/// The connection of one run to its window.
pub struct WindowLink {
    run_id: String,
    media: WindowMedia,
    ask: Ask,
    inbox: Arc<WindowInbox>,
    wait: Duration,
    answer: OnceCell<Answer>,
}

/// The checks of the window: `(check id, name, step of the window, step it depends on)`.
pub const STEPS: [(&str, &str, &str, Option<&str>); 5] = [
    (
        "window.video_play",
        "Video plays in the window",
        "video-play",
        None,
    ),
    (
        "window.video_seek",
        "Video seeks in the window",
        "video-seek",
        Some("window.video_play"),
    ),
    (
        "window.audio_play",
        "Audio plays in the window",
        "audio-play",
        None,
    ),
    (
        "window.media_range",
        "Range read with fetch",
        "media-range",
        None,
    ),
    ("window.pdf_render", "PDF page is drawn", "pdf-render", None),
];

const ANSWERS: &str = "window.answers";

impl WindowLink {
    pub fn new(
        run_id: impl Into<String>,
        media: WindowMedia,
        ask: Ask,
        inbox: Arc<WindowInbox>,
        wait: Duration,
    ) -> Self {
        Self {
            run_id: run_id.into(),
            media,
            ask,
            inbox,
            wait,
            answer: OnceCell::new(),
        }
    }

    /// Asks the window once and keeps its answer for the other checks.
    async fn answer(&self, progress: &Progress) -> &Answer {
        self.answer
            .get_or_init(|| async {
                let names: Vec<String> = STEPS.iter().map(|step| step.2.to_owned()).collect();
                let receiver = self.inbox.expect(&self.run_id);
                progress.step("waiting for the window");
                (self.ask)(WindowRequest {
                    run_id: self.run_id.clone(),
                    checks: names.clone(),
                    media: self.media.clone(),
                });
                match tokio::time::timeout(self.wait, receiver).await {
                    Ok(Ok(steps)) => Ok(steps
                        .into_iter()
                        .map(|step| (step.name.clone(), step))
                        .collect()),
                    Ok(Err(_)) => Err("the window's answer was dropped".to_owned()),
                    Err(_) => {
                        self.inbox.forget(&self.run_id);
                        Err(format!(
                            "the window did not answer within {} ms after it was asked for {}; \
                             stopped at: waiting for the window",
                            self.wait.as_millis(),
                            names.join(", ")
                        ))
                    }
                }
            })
            .await
    }
}

fn judge(step: &WindowStep) -> Outcome {
    if step.ok {
        return Outcome::Passed;
    }
    Outcome::Failed {
        tried: format!("ran {} in the window", step.name),
        seen: step.detail.clone().unwrap_or_else(|| "failed".to_owned()),
    }
}

/// The suite `window`: the first check is the answer itself, the others read their step from it.
pub fn suite(link: Arc<WindowLink>) -> Suite {
    let first = link.clone();
    let mut checks = vec![Check {
        id: ANSWERS,
        name: "The window answers",
        depends_on: &[],
        deadline: link.wait + Duration::from_secs(5),
        run: Box::new(move |progress| {
            let link = first.clone();
            Box::pin(async move {
                match link.answer(&progress).await {
                    Ok(_) => Outcome::Passed,
                    Err(seen) => Outcome::Failed {
                        tried: "asked the window to run its checks".to_owned(),
                        seen: seen.clone(),
                    },
                }
            })
        }),
    }];
    for (id, name, step_name, depends) in STEPS {
        let link = link.clone();
        let deps: &'static [&'static str] = match depends {
            Some(_) => &[ANSWERS, "window.video_play"],
            None => &[ANSWERS],
        };
        checks.push(Check {
            id,
            name,
            depends_on: deps,
            deadline: Duration::from_secs(5),
            run: Box::new(move |progress| {
                let link = link.clone();
                Box::pin(async move {
                    match link.answer(&progress).await {
                        Err(seen) => Outcome::Failed {
                            tried: "asked the window to run its checks".to_owned(),
                            seen: seen.clone(),
                        },
                        Ok(steps) => steps.get(step_name).map_or_else(
                            || Outcome::Failed {
                                tried: format!("ran {step_name} in the window"),
                                seen: format!("the window did not report {step_name}"),
                            },
                            judge,
                        ),
                    }
                })
            }),
        });
    }
    Suite {
        id: "window",
        checks,
    }
}
