//! What an extension has running when the user is about to disable, update or remove it, and how
//! the change is told to wait or to end (spec 110 FR-033, research R16): `extension_running_work`,
//! `extension_change_escalate` and the `running` choice of the three changing commands.

use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::{escalate, mode_of, running_work, RunningChoice};
use crate::extensions::backend::gate::ChangeMode;
use crate::extensions::background::ActivityKind;
use crate::extensions::host::ExtensionHost;

fn enter(host: &ExtensionHost, extension: Uuid) -> crate::extensions::backend::gate::Entered {
    host.backend_gate
        .enter(extension, Instant::now() + Duration::from_secs(10), 4, 32)
        .expect("entered")
}

#[test]
fn an_idle_extension_reports_nothing_running() {
    let host = ExtensionHost::default();
    let work = running_work(&host, Uuid::new_v4());
    assert_eq!(work.invocations, 0);
    assert!(!work.user_waiting);
    assert!(work.kept.is_empty());
}

#[test]
fn running_invocations_a_waiting_dialog_and_kept_activity_are_reported() {
    let host = ExtensionHost::default();
    let extension = Uuid::new_v4();
    let bundle = Uuid::new_v4();
    let frame = host.frames.open(extension, bundle, "tab").frame.clone();
    let _first = enter(&host, extension);
    let _second = enter(&host, extension);
    host.mail_watches.insert_for_test(extension);
    let (answer, _heard) = channel();
    assert!(host.open_dialog("request-1", &frame, answer));

    let work = running_work(&host, extension);
    assert_eq!(work.invocations, 2);
    assert!(work.user_waiting);
    assert_eq!(work.kept.len(), 1);
    assert_eq!(work.kept[0].kind, ActivityKind::MailWatch);
}

#[test]
fn a_dialog_without_a_running_invocation_is_not_a_waiting_call() {
    let host = ExtensionHost::default();
    let extension = Uuid::new_v4();
    let frame = host
        .frames
        .open(extension, Uuid::new_v4(), "tab")
        .frame
        .clone();
    let (answer, _heard) = channel();
    assert!(host.open_dialog("request-1", &frame, answer));
    let work = running_work(&host, extension);
    assert_eq!(work.invocations, 0);
    assert!(!work.user_waiting, "nothing waits for the answer");
}

#[test]
fn another_extensions_work_is_not_reported() {
    let host = ExtensionHost::default();
    let (mine, other) = (Uuid::new_v4(), Uuid::new_v4());
    let _call = enter(&host, other);
    host.mail_watches.insert_for_test(other);
    let work = running_work(&host, mine);
    assert_eq!(work.invocations, 0);
    assert!(work.kept.is_empty());
}

#[test]
fn no_choice_means_end_and_wait_means_wait() {
    assert_eq!(mode_of(None), ChangeMode::End);
    assert_eq!(mode_of(Some(RunningChoice::End)), ChangeMode::End);
    assert_eq!(mode_of(Some(RunningChoice::Wait)), ChangeMode::Wait);
}

#[test]
fn a_waiting_change_applies_after_the_call_and_escalating_ends_it_at_once() {
    let host = Arc::new(ExtensionHost::default());
    let extension = Uuid::new_v4();

    // Waiting: the call finishes on its own, the change runs after it.
    let call = enter(&host, extension);
    let flag = Arc::clone(call.cancel());
    let finisher = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        let cancelled = flag.load(std::sync::atomic::Ordering::Acquire);
        drop(call);
        cancelled
    });
    let ran = host.backend_change_with(extension, mode_of(Some(RunningChoice::Wait)), || true);
    assert!(ran);
    assert!(
        !finisher.join().expect("thread"),
        "the call was not cancelled"
    );

    // Escalating: a call that never ends by itself is cancelled and the change goes on.
    let stuck = enter(&host, extension);
    let flag = Arc::clone(stuck.cancel());
    let stuck_thread = std::thread::spawn(move || {
        let start = Instant::now();
        while !flag.load(std::sync::atomic::Ordering::Acquire) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "never told to stop"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        drop(stuck);
    });
    let change_id = Uuid::new_v4();
    let changer = {
        let host = Arc::clone(&host);
        std::thread::spawn(move || {
            host.backend_change_with_id(extension, ChangeMode::Wait, Some(change_id), || 1)
        })
    };
    let start = Instant::now();
    while host.backend_gate.running(extension) == 0 || !changer_waiting(&host, extension) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "the change never waited"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    escalate(&host, &extension.to_string(), &change_id.to_string()).expect("escalate");
    assert_eq!(changer.join().expect("the change"), 1);
    stuck_thread.join().expect("thread");
}

/// A change is waiting once a new call is refused to enter at once: the gate is `applying`.
fn changer_waiting(host: &ExtensionHost, extension: Uuid) -> bool {
    host.backend_gate.is_applying(extension)
}

#[test]
fn an_extension_id_that_is_no_id_is_refused_with_the_usual_error() {
    let host = ExtensionHost::default();
    assert!(matches!(
        escalate(&host, "not-a-uuid", "not-a-change-id"),
        Err(crate::error::HaexError::ExtensionNotFound)
    ));
}
