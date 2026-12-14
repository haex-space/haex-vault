//! Tests of the checks the window runs (spec 111 T028, R6): the app asks, the window answers by
//! command, a window that stays silent is a failed check that says where it stopped.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::suite::{validate, Outcome, Progress, Suite};
use super::window_checks::{
    suite, Ask, WindowInbox, WindowLink, WindowMedia, WindowRequest, WindowStep, STEPS,
};

fn media() -> WindowMedia {
    WindowMedia {
        video: "http://127.0.0.1:1/video".to_owned(),
        audio: "http://127.0.0.1:1/audio".to_owned(),
        pdf: "http://127.0.0.1:1/pdf".to_owned(),
    }
}

fn step(name: &str, ok: bool, detail: Option<&str>) -> WindowStep {
    WindowStep {
        name: name.to_owned(),
        ok,
        detail: detail.map(str::to_owned),
    }
}

/// A link whose window answers at once with `answer` of the names it was asked for.
fn answering(
    answer: impl Fn(&[String]) -> Vec<WindowStep> + Send + Sync + 'static,
) -> (Arc<WindowLink>, Arc<AtomicUsize>) {
    let inbox = Arc::new(WindowInbox::default());
    let asked = Arc::new(AtomicUsize::new(0));
    let (to_inbox, counted) = (inbox.clone(), asked.clone());
    let ask: Ask = Arc::new(move |request: WindowRequest| {
        counted.fetch_add(1, Ordering::SeqCst);
        to_inbox
            .deliver(&request.run_id, answer(&request.checks))
            .expect("somebody waits");
    });
    let link = WindowLink::new("run-1", media(), ask, inbox, Duration::from_secs(5));
    (Arc::new(link), asked)
}

async fn run(suite: &Suite, id: &str) -> Outcome {
    let check = suite
        .checks
        .iter()
        .find(|check| check.id == id)
        .unwrap_or_else(|| panic!("no check {id}"));
    (check.run)(Progress::default()).await
}

#[test]
fn the_suite_is_valid_and_every_step_hangs_on_the_answer_of_the_window() {
    let (link, _) = answering(|_| Vec::new());
    let suite = suite(link);
    validate(std::slice::from_ref(&suite)).expect("a usable suite");
    assert_eq!(suite.checks[0].id, "window.answers");
    for check in &suite.checks[1..] {
        assert!(
            check.depends_on.contains(&"window.answers"),
            "{} runs only when the window answered",
            check.id
        );
    }
    assert_eq!(suite.checks.len(), STEPS.len() + 1);
}

#[tokio::test]
async fn the_window_is_asked_once_for_all_steps_and_each_check_reads_its_own() {
    let (link, asked) = answering(|names| {
        names
            .iter()
            .map(|name| step(name, name != "pdf-render", Some("seen")))
            .collect()
    });
    let suite = suite(link);
    assert_eq!(run(&suite, "window.answers").await, Outcome::Passed);
    assert_eq!(run(&suite, "window.video_play").await, Outcome::Passed);
    match run(&suite, "window.pdf_render").await {
        Outcome::Failed { tried, seen } => {
            assert!(tried.contains("window"), "{tried}");
            assert_eq!(seen, "seen");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        asked.load(Ordering::SeqCst),
        1,
        "one question for all steps"
    );
}

#[tokio::test]
async fn a_step_the_window_did_not_report_is_a_failed_check() {
    let (link, _) = answering(|_| vec![step("video-play", true, None)]);
    let suite = suite(link);
    assert_eq!(run(&suite, "window.video_play").await, Outcome::Passed);
    match run(&suite, "window.audio_play").await {
        Outcome::Failed { seen, .. } => assert!(seen.contains("audio-play"), "{seen}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_window_that_stays_silent_fails_the_check_and_says_where_it_stopped() {
    let inbox = Arc::new(WindowInbox::default());
    let ask: Ask = Arc::new(|_| {});
    let link = WindowLink::new(
        "run-2",
        media(),
        ask,
        inbox.clone(),
        Duration::from_millis(40),
    );
    let suite = suite(Arc::new(link));
    match run(&suite, "window.answers").await {
        Outcome::Failed { tried, seen } => {
            assert!(tried.contains("asked the window"), "{tried}");
            assert!(seen.contains("did not answer within 40 ms"), "{seen}");
            assert!(
                seen.contains("stopped at: waiting for the window"),
                "{seen}"
            );
        }
        other => panic!("{other:?}"),
    }
    // Nobody waits any more: a late answer is refused and cannot leak into a later run.
    assert!(inbox.deliver("run-2", Vec::new()).is_err());
}

#[test]
fn an_answer_nobody_waits_for_is_refused_and_one_for_another_run_does_not_arrive() {
    let inbox = WindowInbox::default();
    assert!(inbox.deliver("none", Vec::new()).is_err());
    let mut mine = inbox.expect("mine");
    assert!(inbox.deliver("other", vec![step("x", true, None)]).is_err());
    assert!(
        mine.try_recv().is_err(),
        "the answer of another run did not arrive"
    );
    inbox
        .deliver("mine", vec![step("x", true, None)])
        .expect("delivered");
    assert_eq!(mine.try_recv().expect("arrived").len(), 1);
}
