//! When the questions of a session's pages end (spec 126 FR-032): a page asks for as long as the
//! call that operates it is not cancelled. Several calls of an agent may run at a time, but only
//! the one holding the tabs operates pages, so only its cancellation ends their questions.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, MutexGuard};

use tokio_util::sync::CancellationToken;

use super::Session;
use crate::agent_browser::calls::stopped;
use crate::agent_browser::prompts::{self, BrowserAnswer, BrowserQuestion};
use crate::chat::tools::native_action::NativeError;
use crate::locks::lock_or_recover;
use crate::prompt_park::PromptEnd;

/// The call that last operated the pages of a session.
#[derive(Default)]
pub(super) struct PageCall {
    /// The last number given to a call.
    numbered: u64,
    /// The number of the call that has the pages; 0 before the first.
    operating: u64,
    /// Cancelled when that call was. It is replaced, never reset, so a question that waits still
    /// ends when the next call starts at once.
    halted: CancellationToken,
}

/// A call of the agent that runs. Unless it finished, its end halts the session, also when the
/// call is dropped halfway.
pub(in crate::agent_browser) struct RunningCall {
    session: Arc<Session>,
    pub id: u64,
    finished: AtomicBool,
}

impl RunningCall {
    /// The call holds the tabs now, so what the pages ask is asked for it. A call cancelled while
    /// it waited for them is over.
    pub fn operates(&self, cancel: &CancellationToken) -> Result<(), NativeError> {
        {
            let mut call = self.session.page_call();
            call.operating = self.id;
            if call.halted.is_cancelled() {
                call.halted = CancellationToken::new();
            }
        }
        // Looked at last: a cancellation after this finds the call operating and halts it.
        if cancel.is_cancelled() {
            self.session.halt(self.id);
            return Err(stopped());
        }
        Ok(())
    }

    /// The call came to its end by itself; what its pages still ask stays.
    pub fn finish(&self) {
        self.finished.store(true, Ordering::Relaxed);
    }
}

impl Drop for RunningCall {
    fn drop(&mut self) {
        if !self.finished.load(Ordering::Relaxed) {
            self.session.halt(self.id);
        }
    }
}

impl Session {
    fn page_call(&self) -> MutexGuard<'_, PageCall> {
        lock_or_recover(&self.page_call)
    }

    /// Fires when the call that has the pages now was cancelled.
    pub(super) fn page_halted(&self) -> CancellationToken {
        self.page_call().halted.clone()
    }

    pub(in crate::agent_browser) fn call_starts(self: &Arc<Self>) -> RunningCall {
        let id = {
            let mut call = self.page_call();
            call.numbered += 1;
            call.numbered
        };
        RunningCall {
            session: Arc::clone(self),
            id,
            finished: AtomicBool::new(false),
        }
    }

    /// Call `id` was cancelled: when it has the pages, their questions end, and no new one comes
    /// until another call operates them.
    pub(in crate::agent_browser) fn halt(&self, id: u64) {
        let call = self.page_call();
        if call.operating == id {
            call.halted.cancel();
        }
    }

    /// Asks a question that a page set off, for as long as the agent is not stopped.
    pub(super) async fn ask_unless_halted(
        &self,
        question: &BrowserQuestion,
    ) -> Result<BrowserAnswer, PromptEnd> {
        let halted = self.page_call().halted.clone();
        if halted.is_cancelled() {
            return Err(PromptEnd::Cancelled);
        }
        let ended = self.cancel.child_token();
        let asking = prompts::ask(&self.prompts, &self.closed, question, &ended);
        tokio::pin!(asking);
        tokio::select! {
            biased;
            () = halted.cancelled() => {
                ended.cancel();
                // It tells the window that the question is over.
                asking.await
            }
            answer = &mut asking => answer,
        }
    }
}
