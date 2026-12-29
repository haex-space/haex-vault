//! A question to the user that Rust waits for (spec 049, plan K1, research R10): the question goes
//! out through an emitter, the caller parks on a oneshot until the window answers, the time runs
//! out or a token cancels it. The bridge's questions, the storage and contacts questions of
//! `files/agent/prompt.rs` and the action calls of `chat/tools/action_bridge.rs` all park here,
//! each with its own types (T080).
//!
//! What waits here says whether it is a question to the user ([`Parked`]); if it is, it stands in
//! the register of [`crate::consent`] as long as it waits (spec 126 T019).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::consent::{ConsentRegister, OpenTicket, Parked, Yes};
use crate::locks::lock_or_recover;

/// Why a question ended without an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptEnd {
    /// No window could hear it.
    NoWindow,
    /// Nobody answered in time.
    Expired,
    /// The token fired, or [`PromptPark::cancel_all`] ran.
    Cancelled,
}

/// Delivers a question with its id to the window; `false` when no window could hear it.
pub type Emitter<Q> = Arc<dyn Fn(&str, &Q) -> bool + Send + Sync>;

struct Inner<Q, A> {
    emitter: Mutex<Option<Emitter<Q>>>,
    pending: Mutex<HashMap<String, oneshot::Sender<A>>>,
    /// How long an asker that gives up waits.
    patience: Duration,
    register: ConsentRegister,
}

/// Forgets a question when its asker is gone, however that happens.
struct Waiting<'a, Q, A> {
    inner: &'a Inner<Q, A>,
    id: &'a str,
}

impl<Q, A> Drop for Waiting<'_, Q, A> {
    fn drop(&mut self) {
        lock_or_recover(&self.inner.pending).remove(self.id);
    }
}

/// The parked questions of one kind. Cheap to clone.
pub struct PromptPark<Q, A> {
    inner: Arc<Inner<Q, A>>,
}

impl<Q, A> Clone for PromptPark<Q, A> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<Q: Parked<A> + 'static, A: Send + 'static> Default for PromptPark<Q, A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Q: Parked<A> + 'static, A: Send + 'static> PromptPark<Q, A> {
    /// The questions wait until they are answered or their asker is gone.
    pub fn new() -> Self {
        Self::with_patience(Duration::MAX)
    }

    /// `patience` counts only for what says so ([`Parked::asker_gives_up`]).
    pub fn with_patience(patience: Duration) -> Self {
        Self::in_register(patience, crate::consent::register().clone())
    }

    /// With a register of its own, for a test.
    pub(crate) fn in_register(patience: Duration, register: ConsentRegister) -> Self {
        Self {
            inner: Arc::new(Inner {
                emitter: Mutex::new(None),
                pending: Mutex::new(HashMap::new()),
                patience,
                register,
            }),
        }
    }

    /// Set once the window exists (from `setup()`), or by a test.
    pub fn set_emitter(&self, emitter: Emitter<Q>) {
        *lock_or_recover(&self.inner.emitter) = Some(emitter);
    }

    /// Set the emitter only when no emitter has been set yet.
    pub fn set_emitter_once(&self, emitter: Emitter<Q>) -> bool {
        let mut configured = lock_or_recover(&self.inner.emitter);
        if configured.is_some() {
            return false;
        }
        *configured = Some(emitter);
        true
    }

    /// Whether a window can be asked yet.
    pub fn has_emitter(&self) -> bool {
        lock_or_recover(&self.inner.emitter).is_some()
    }

    /// Asks and waits. `on_id` learns the id before the question goes out, so a caller can tie it
    /// to its own state (a cancel event, a dedupe map).
    pub async fn ask(
        &self,
        question: &Q,
        cancel: &CancellationToken,
        on_id: impl FnOnce(&str),
    ) -> Result<A, PromptEnd> {
        let emitter = lock_or_recover(&self.inner.emitter)
            .clone()
            .ok_or(PromptEnd::NoWindow)?;
        let id = Uuid::new_v4().to_string();
        let (sender, receiver) = oneshot::channel();
        self.pending().insert(id.clone(), sender);
        let _waiting = Waiting {
            inner: &self.inner,
            id: &id,
        };
        on_id(&id);
        let open = self.enter(&id, question);
        if emitter(&id, question) {
            // Cancellation can emit a close before the window receives this request.
            // Repeat only the notice, without changing the registered decision.
            if open.is_some() && !self.pending().contains_key(&id) {
                self.inner.register.notify_closed(&id);
            }
            tokio::select! {
                biased;
                _ = cancel.cancelled() => Err(PromptEnd::Cancelled),
                answer = receiver => answer.map_err(|_| PromptEnd::Cancelled),
                _ = tokio::time::sleep(self.inner.patience), if question.asker_gives_up() => Err(PromptEnd::Expired),
            }
        } else {
            Err(PromptEnd::NoWindow)
        }
    }

    fn enter(&self, id: &str, question: &Q) -> Option<OpenTicket> {
        let consent = question.consent()?;
        let (yes, missing) = match consent.yes {
            Yes::Answer(answer) => (Some(answer), None),
            Yes::Needs(missing) => (None, Some(missing)),
        };
        let no = consent.no;
        let park = self.clone();
        let parked = id.to_owned();
        let decide = move |said_yes: bool| {
            let answer = if said_yes { yes } else { Some(no) };
            answer.is_some_and(|answer| park.answer(&parked, answer))
        };
        let register = &self.inner.register;
        Some(register.enter(id, consent.facts, missing, Box::new(decide)))
    }

    /// The window's answer; `false` for an unknown or already answered id.
    pub fn answer(&self, id: &str, answer: A) -> bool {
        let Some(sender) = self.pending().remove(id) else {
            return false;
        };
        // Before the asker resumes, so that the register never asks about an answered question.
        self.inner.register.close(id);
        sender.send(answer).is_ok()
    }

    /// Ends every waiting question as [`PromptEnd::Cancelled`].
    pub fn cancel_all(&self) {
        let ended: Vec<_> = self.pending().drain().collect();
        for (id, _) in &ended {
            self.inner.register.close(id);
        }
    }

    /// How many questions wait.
    pub fn waiting(&self) -> usize {
        self.pending().len()
    }

    fn pending(&self) -> MutexGuard<'_, HashMap<String, oneshot::Sender<A>>> {
        lock_or_recover(&self.inner.pending)
    }
}

#[cfg(test)]
#[path = "prompt_park_tests.rs"]
mod tests;
