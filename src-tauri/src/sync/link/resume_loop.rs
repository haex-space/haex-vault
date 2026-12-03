//! What the new device does between a break and the end of the link (spec 106, FR-010 to FR-013,
//! research R8): it waits, tries to continue, and gives up only for a reason that will not go away.
//!
//! A pure loop over a [`Resumer`] that does the real work (dial, exchange, the stored refusal
//! count), so the timing and the rules are tested without a network: retries after 2 s, 5 s and
//! 15 s and then every 30 s; [`ResumeNow`] retries at once and does nothing while a try runs;
//! three refusals in a row, the end of the retention time and a mismatch end the link with
//! [`LinkFailure::CannotContinue`]; a failure that is not about the connection ends it as the
//! first exchange would have.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::sync::link::pending::MAX_AGE_MS;
use crate::sync::link::status::LinkFailure;

/// Waits between tries after 0, 1 and 2 earlier tries; the last repeats.
const DELAYS: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
];
/// The wait after the three above.
const STEADY: Duration = Duration::from_secs(30);
/// Refusals in a row that end the link (FR-013).
pub const REFUSALS_THAT_END_IT: u32 = 3;

/// How one try ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tried {
    /// The link was continued to its end.
    Linked,
    /// The main device closed the connection without an answer: it does not know the link, or does
    /// not accept the proof (FR-013).
    Refused,
    /// The main device could not be reached, or the connection broke on the way; `reached_proof`
    /// says it got as far as the main device's proof, which a stranger cannot give.
    Lost { reached_proof: bool },
    /// The link cannot be continued, whatever is tried: the two devices no longer fit, or the main
    /// device ended the link.
    CannotContinue,
    /// Ends the link for a reason that is not the connection (the storage is full, say).
    Failed(LinkFailure),
}

/// Whether the loop is waiting or a try runs, for what the person sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    Waiting,
    Reconnecting,
}

/// What the loop needs from the outside.
#[allow(async_fn_in_trait)]
pub trait Resumer {
    /// One try to continue.
    async fn attempt(&mut self) -> Tried;
    /// Counts one more refusal in the stored record and returns the count of refusals in a row.
    fn count_refusal(&mut self) -> Result<u32, LinkFailure>;
    /// A connection got as far as the proof: the refusals before it do not count any more.
    fn reset_refusals(&mut self) -> Result<(), LinkFailure>;
    /// The loop waits or tries.
    fn paused(&mut self, state: Pause);
    /// Milliseconds since the epoch.
    fn now_ms(&self) -> u64;
}

/// Asks a waiting loop to try at once; does nothing when it is not waiting, and is not stored for
/// later.
#[derive(Clone, Default)]
pub struct ResumeNow(Arc<Notify>);

impl ResumeNow {
    pub fn now(&self) {
        self.0.notify_waiters();
    }
}

/// How the loop ended without linking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Failed(LinkFailure),
    /// The person cancelled.
    Cancelled,
}

/// Runs until the link is continued or ended. `started_at` is when the transfer began: the
/// retention time counts from there (research R11).
pub async fn run<R: Resumer>(
    resumer: &mut R,
    started_at: i64,
    resume_now: &ResumeNow,
    cancel: &CancellationToken,
) -> Result<(), Ended> {
    let expires_at = u64::try_from(started_at)
        .unwrap_or(0)
        .saturating_add(MAX_AGE_MS as u64);
    let mut tries = 0usize;
    loop {
        resumer.paused(Pause::Waiting);
        let wait = DELAYS.get(tries).copied().unwrap_or(STEADY);
        let left = Duration::from_millis(expires_at.saturating_sub(resumer.now_ms()));
        // Woken for the retention time too: nothing is tried after it.
        let waited = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(Ended::Cancelled),
            _ = resume_now.0.notified() => true,
            _ = tokio::time::sleep(wait.min(left)) => false,
        };
        let _ = waited;
        if resumer.now_ms() >= expires_at {
            return Err(Ended::Failed(LinkFailure::CannotContinue));
        }
        resumer.paused(Pause::Reconnecting);
        let tried = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(Ended::Cancelled),
            tried = resumer.attempt() => tried,
        };
        tries += 1;
        match tried {
            Tried::Linked => return Ok(()),
            Tried::Refused => {
                let refusals = resumer.count_refusal().map_err(Ended::Failed)?;
                if refusals >= REFUSALS_THAT_END_IT {
                    return Err(Ended::Failed(LinkFailure::CannotContinue));
                }
            }
            Tried::Lost { reached_proof } => {
                if reached_proof {
                    resumer.reset_refusals().map_err(Ended::Failed)?;
                }
            }
            Tried::CannotContinue => return Err(Ended::Failed(LinkFailure::CannotContinue)),
            Tried::Failed(failure) => return Err(Ended::Failed(failure)),
        }
    }
}

#[cfg(test)]
#[path = "resume_loop_tests.rs"]
mod tests;
