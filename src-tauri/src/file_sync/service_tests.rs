//! Holding a rule stopped while it changes.

use std::time::Duration;

use super::*;

/// A session whose loop never answers, and the commands it gets.
fn session() -> (
    FileSyncState,
    Arc<Session>,
    tokio::sync::mpsc::UnboundedReceiver<Command>,
) {
    let (commands, received) = unbounded_channel();
    let session = Arc::new(Session {
        device: "d".to_owned(),
        commands,
        shared: Arc::default(),
    });
    let state = FileSyncState::default();
    state.set(Some(Arc::clone(&session)));
    (state, session, received)
}

#[tokio::test]
async fn a_caller_that_goes_away_while_it_waits_lets_go_of_the_rule() {
    let (state, session, mut received) = session();

    let waited = tokio::time::timeout(
        Duration::from_millis(20),
        state.cancel_and_wait("r1".to_owned()),
    );
    assert!(waited.await.is_err(), "the run never stops");

    assert!(matches!(received.try_recv(), Ok(Command::Cancel(id)) if id == "r1"));
    assert!(matches!(received.try_recv(), Ok(Command::ReleaseCancel(id)) if id == "r1"));
    assert!(lock_or_recover(&session.shared).cancel_holders.is_empty());
}

#[tokio::test]
async fn a_rule_stays_stopped_until_the_last_hold_goes() {
    let (state, session, mut received) = session();
    let id = || "r1".to_owned();
    let (first, second) = tokio::join!(state.cancel_and_wait(id()), async {
        tokio::task::yield_now().await;
        lock_or_recover(&session.shared)
            .cancel_processed
            .insert(id());
        state.cancel_and_wait(id()).await
    });

    drop(first);
    let released = |received: &mut tokio::sync::mpsc::UnboundedReceiver<Command>| {
        std::iter::from_fn(|| received.try_recv().ok())
            .filter(|command| matches!(command, Command::ReleaseCancel(_)))
            .count()
    };
    assert_eq!(released(&mut received), 0);
    drop(second);
    assert_eq!(released(&mut received), 1);
}
