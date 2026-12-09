use std::sync::mpsc;

use super::super::mod_tests::{connected, FakeBrowser};
use super::*;

#[test]
fn the_path_has_enough_steps_and_ends_on_the_target() {
    let steps = path((10.0, 20.0), (110.0, 70.0));
    assert!(steps.len() >= MIN_STEPS);
    assert_eq!(steps.last(), Some(&(110.0, 70.0)));
    assert!(steps.windows(2).all(|pair| pair[0].0 < pair[1].0));
}

/// Runs a fake browser: every command it gets is passed on; `answers` says whether it replies.
fn fake(
    mut browser: FakeBrowser,
    mut answers: impl FnMut(&Value) -> bool + Send + 'static,
) -> mpsc::Receiver<Value> {
    let (seen, commands) = mpsc::channel();
    std::thread::spawn(move || {
        while let Some(command) = browser.try_command() {
            let answer = answers(&command);
            let id = command["id"].clone();
            let _ = seen.send(command);
            if answer {
                browser.send(json!({ "id": id, "result": {} }));
            }
        }
    });
    commands
}

/// The commands up to and including the end of interception.
fn until_off(commands: &mpsc::Receiver<Value>) -> Vec<Value> {
    let mut all = Vec::new();
    while let Ok(command) = commands.recv_timeout(Duration::from_secs(3)) {
        let off =
            command["method"] == "Input.setInterceptDrags" && command["params"]["enabled"] == false;
        all.push(command);
        if off {
            return all;
        }
    }
    panic!("interception was never ended: {all:?}");
}

fn release(commands: &[Value]) -> &Value {
    commands
        .iter()
        .find(|command| command["params"]["type"] == "mouseReleased")
        .expect("a release")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_button_is_released_when_the_caller_stops_waiting() {
    let (connection, browser) = connected();
    let (pressed, wait_pressed) = mpsc::channel();
    let (go, gate) = mpsc::channel::<()>();
    let commands = fake(browser, move |command| {
        if command["params"]["type"] == "mousePressed" {
            pressed.send(()).unwrap();
            gate.recv().unwrap();
        }
        true
    });
    let events = connection.subscribe(Some("S1"));
    let caller = tokio::spawn(drag(
        Arc::new(connection),
        "S1".to_owned(),
        events,
        (10.0, 20.0),
        (110.0, 70.0),
    ));
    tokio::task::spawn_blocking(move || wait_pressed.recv().unwrap())
        .await
        .unwrap();
    // Stop: the action is dropped while the button is down.
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    go.send(()).unwrap();
    let sent = tokio::task::spawn_blocking(move || until_off(&commands))
        .await
        .unwrap();
    assert_eq!(release(&sent)["params"]["buttons"], 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_drag_that_is_too_slow_is_released_where_the_pointer_was_sent() {
    let (connection, browser) = connected();
    let mut moves = 0;
    let commands = fake(browser, move |command| {
        if command["params"]["type"] == "mouseMoved" && command["params"]["buttons"] == 1 {
            moves += 1;
            // The fourth move of the drag is never answered.
            return moves != 4;
        }
        true
    });
    let mut events = connection.subscribe(Some("S1"));
    let (from, to) = (10.0, 20.0);
    let ended = run(
        &connection,
        "S1",
        &mut events,
        (from, to),
        (110.0, 70.0),
        Duration::from_millis(300),
        Duration::from_secs(2),
    )
    .await;
    assert_eq!(ended, Ok(Dragged::TooSlow));
    let sent = tokio::task::spawn_blocking(move || until_off(&commands))
        .await
        .unwrap();
    let stuck = path((from, to), (110.0, 70.0))[3];
    assert_eq!(release(&sent)["params"]["x"], stuck.0);
    assert_eq!(release(&sent)["params"]["y"], stuck.1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_browser_that_does_not_answer_the_release_is_closed() {
    let (connection, browser) = connected();
    let _commands = fake(browser, |command| {
        command["params"]["type"] != "mouseReleased"
    });
    let mut events = connection.subscribe(Some("S1"));
    let ended = run(
        &connection,
        "S1",
        &mut events,
        (10.0, 20.0),
        (110.0, 70.0),
        Duration::from_secs(2),
        Duration::from_millis(200),
    )
    .await;
    assert!(
        matches!(ended, Err(BrowserError::Unavailable(_))),
        "{ended:?}"
    );
    for _ in 0..40 {
        if connection.is_closed() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the connection was not closed");
}
