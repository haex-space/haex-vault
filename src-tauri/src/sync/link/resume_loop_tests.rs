use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

use super::*;

/// A resumer whose tries come from a list and whose clock is the (paused) test clock.
struct Script {
    tries: VecDeque<Tried>,
    started: Instant,
    /// The time of every try, in seconds since the start.
    at: Vec<u64>,
    refusals: u32,
    states: Vec<Pause>,
    /// The clock jumps by this much when a try begins, to cross the retention time.
    skew_ms: u64,
}

impl Script {
    fn new(tries: impl IntoIterator<Item = Tried>) -> Self {
        Self {
            tries: tries.into_iter().collect(),
            started: Instant::now(),
            at: Vec::new(),
            refusals: 0,
            states: Vec::new(),
            skew_ms: 0,
        }
    }
}

impl Resumer for Script {
    async fn attempt(&mut self) -> Tried {
        self.at.push(self.started.elapsed().as_secs());
        self.tries.pop_front().expect("a scripted try")
    }

    fn count_refusal(&mut self) -> Result<u32, LinkFailure> {
        self.refusals += 1;
        Ok(self.refusals)
    }

    fn reset_refusals(&mut self) -> Result<(), LinkFailure> {
        self.refusals = 0;
        Ok(())
    }

    fn paused(&mut self, state: Pause) {
        self.states.push(state);
    }

    fn now_ms(&self) -> u64 {
        // The test clock starts at one second after the epoch, the transfer at zero.
        1_000 + self.started.elapsed().as_millis() as u64 + self.skew_ms
    }
}

fn lost() -> Tried {
    Tried::Lost {
        reached_proof: false,
    }
}

async fn run_script(script: &mut Script) -> Result<(), Ended> {
    run(script, 0, &ResumeNow::default(), &CancellationToken::new()).await
}

#[tokio::test(start_paused = true)]
async fn tries_come_after_two_five_and_fifteen_seconds_and_then_every_thirty() {
    let mut script = Script::new([lost(), lost(), lost(), lost(), lost(), Tried::Linked]);

    run_script(&mut script).await.expect("linked at last");

    // 2 s, then 5 s later, 15 s later, 30 s later, 30 s later, 30 s later.
    assert_eq!(script.at, [2, 7, 22, 52, 82, 112]);
}

#[tokio::test(start_paused = true)]
async fn a_try_shows_the_person_that_it_is_reconnecting_and_the_wait_that_it_is_not() {
    let mut script = Script::new([lost(), Tried::Linked]);

    run_script(&mut script).await.expect("linked");

    assert_eq!(
        script.states,
        [
            Pause::Waiting,
            Pause::Reconnecting,
            Pause::Waiting,
            Pause::Reconnecting
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn resume_now_tries_at_once_while_waiting() {
    let mut script = Script::new([lost(), Tried::Linked]);
    let now = ResumeNow::default();
    let cancel = CancellationToken::new();
    let clock = Instant::now();
    let waker = now.clone();
    let wake = async move {
        // Well inside the first wait of two seconds.
        tokio::time::sleep(Duration::from_millis(100)).await;
        waker.now();
    };

    let (result, ()) = tokio::join!(run(&mut script, 0, &now, &cancel), wake);

    result.expect("linked");
    assert_eq!(
        script.at[0], 0,
        "the first try did not wait for the two seconds"
    );
    assert!(clock.elapsed() < Duration::from_secs(10));
}

#[tokio::test(start_paused = true)]
async fn resume_now_while_a_try_runs_changes_nothing_later() {
    // A call that finds nobody waiting is not kept for the next wait.
    let now = ResumeNow::default();
    now.now();
    let mut script = Script::new([lost(), Tried::Linked]);

    run(&mut script, 0, &now, &CancellationToken::new())
        .await
        .expect("linked");

    assert_eq!(script.at, [2, 7], "the early call did not shorten the wait");
}

#[tokio::test(start_paused = true)]
async fn three_refusals_in_a_row_end_the_link() {
    let mut script = Script::new([Tried::Refused, Tried::Refused, Tried::Refused]);

    let ended = run_script(&mut script).await;

    assert_eq!(ended, Err(Ended::Failed(LinkFailure::CannotContinue)));
    assert_eq!(script.at.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_reached_the_proof_resets_the_refusals() {
    let mut script = Script::new([
        Tried::Refused,
        Tried::Refused,
        Tried::Lost {
            reached_proof: true,
        },
        Tried::Refused,
        Tried::Refused,
        Tried::Linked,
    ]);

    run_script(&mut script)
        .await
        .expect("two and two are not three in a row");

    assert_eq!(script.at.len(), 6);
}

#[tokio::test(start_paused = true)]
async fn a_loss_that_never_reached_the_proof_does_not_reset_the_refusals() {
    let mut script = Script::new([Tried::Refused, Tried::Refused, lost(), Tried::Refused]);

    let ended = run_script(&mut script).await;

    assert_eq!(ended, Err(Ended::Failed(LinkFailure::CannotContinue)));
}

#[tokio::test(start_paused = true)]
async fn the_end_of_the_retention_time_ends_the_link() {
    let mut script = Script::new(std::iter::repeat_n(lost(), 4_000));

    let ended = run_script(&mut script).await;

    assert_eq!(ended, Err(Ended::Failed(LinkFailure::CannotContinue)));
    let last = *script.at.last().expect("tries were made");
    assert!(
        last < 24 * 60 * 60,
        "nothing is tried after 24 hours: {last}"
    );
    assert!(last > 24 * 60 * 60 - 60, "tries go on until then: {last}");
}

#[tokio::test(start_paused = true)]
async fn nothing_is_tried_when_the_time_ran_out_while_waiting() {
    let mut script = Script::new([]);
    script.skew_ms = MAX_AGE_MS as u64;

    let ended = run_script(&mut script).await;

    assert_eq!(ended, Err(Ended::Failed(LinkFailure::CannotContinue)));
    assert!(script.at.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_mismatch_ends_the_link_at_once() {
    let mut script = Script::new([Tried::CannotContinue]);

    assert_eq!(
        run_script(&mut script).await,
        Err(Ended::Failed(LinkFailure::CannotContinue))
    );
}

#[tokio::test(start_paused = true)]
async fn a_failure_that_is_not_the_connection_ends_the_link_and_is_not_a_pause() {
    let mut script = Script::new([Tried::Failed(LinkFailure::Incompatible)]);

    assert_eq!(
        run_script(&mut script).await,
        Err(Ended::Failed(LinkFailure::Incompatible))
    );
    assert_eq!(script.at.len(), 1, "no second try");
}

#[tokio::test(start_paused = true)]
async fn cancelling_while_waiting_ends_the_loop_without_a_try() {
    let mut script = Script::new([]);
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let cancelling = async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        stop.cancel();
    };

    let now = ResumeNow::default();
    let (ended, ()) = tokio::join!(run(&mut script, 0, &now, &cancel), cancelling);

    assert_eq!(ended, Err(Ended::Cancelled));
    assert!(script.at.is_empty());
}
