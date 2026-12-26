//! The one permission question at a time (`tauri_plugin_haex_android::ask_in_turn`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tauri_plugin_haex_android::{ask_in_turn, PermissionState};

/// How long a call that must not get through is given to do so.
const WAIT: Duration = Duration::from_millis(200);
/// How long a call that must get through may take on a loaded machine.
const LIMIT: Duration = Duration::from_secs(10);

fn open(state: PermissionState) -> bool {
    state == PermissionState::Prompt
}

#[test]
fn a_question_waits_for_the_open_one_and_a_settled_state_does_not() {
    let (asked, first_asked) = mpsc::channel();
    let (answer, answered) = mpsc::channel::<()>();
    let (second_asked, second) = mpsc::channel();
    let first_open = &AtomicBool::new(false);

    thread::scope(|scope| {
        // `move`: the receiver goes into this thread, it cannot be shared.
        scope.spawn(move || {
            ask_in_turn::<()>(
                || Ok(PermissionState::Prompt),
                open,
                || {
                    first_open.store(true, Ordering::SeqCst);
                    asked.send(()).unwrap();
                    answered.recv_timeout(LIMIT).unwrap();
                    first_open.store(false, Ordering::SeqCst);
                    Ok(PermissionState::Granted)
                },
            )
        });
        first_asked.recv_timeout(LIMIT).unwrap();

        let settled = ask_in_turn::<()>(
            || Ok(PermissionState::Denied),
            open,
            || panic!("a settled permission is not asked for"),
        );
        assert_eq!(settled, Ok(PermissionState::Denied));
        assert!(first_open.load(Ordering::SeqCst));

        scope.spawn(move || {
            ask_in_turn::<()>(
                || Ok(PermissionState::Prompt),
                open,
                || {
                    second_asked
                        .send(first_open.load(Ordering::SeqCst))
                        .unwrap();
                    Ok(PermissionState::Granted)
                },
            )
        });
        assert!(second.recv_timeout(WAIT).is_err());

        answer.send(()).unwrap();
        assert_eq!(second.recv_timeout(LIMIT), Ok(false));
    });
}

#[test]
fn a_state_settled_while_waiting_is_not_asked_for_again() {
    let checks = AtomicBool::new(false);

    let state = ask_in_turn::<()>(
        || {
            Ok(if checks.swap(true, Ordering::SeqCst) {
                PermissionState::Granted
            } else {
                PermissionState::Prompt
            })
        },
        open,
        || panic!("the other question has answered it"),
    );

    assert_eq!(state, Ok(PermissionState::Granted));
}
