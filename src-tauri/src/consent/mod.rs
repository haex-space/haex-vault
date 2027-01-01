//! One register for every open question to the user (spec 126 FR-029 to FR-032, research R14).
//!
//! Each module asks with its own event and its own answer. What they have in common is here: which
//! questions are open, what they are about, and a yes or a no that means the same as a click in
//! the window. The voice conversation reads them out and decides them. No question stops or pauses
//! an agent at the screen (spec 126 FR-016a); a look is only refused while a window can show data
//! of the password manager to a profile without that right (FR-017).
//!
//! The register is one per process, as a process holds one vault session.

mod facts;

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use tokio::sync::watch;
// Tokio's clock, so that a test can move it.
use tokio::time::Instant;

use crate::locks::lock_or_recover;

pub use facts::{Asker, ConsentKind, Effect, Facts, Lasts};

/// How long a password question or dialog still counts after it closed: the window takes it away
/// only once it heard of that.
pub(crate) const PASSWORDS_LINGER: Duration = Duration::from_millis(500);

/// What the user lets happen with a plain yes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Yes<A> {
    Answer(A),
    /// A yes alone does not say enough; the user has to say this too.
    Needs(Missing),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// Which of the offered entries.
    Choice,
    /// The tag for new entries.
    Tag,
    /// The password of the vault.
    Passphrase,
    /// Nothing does: the question can only be refused.
    YesNotOffered,
}

/// What a question is about, and what a yes and a no answer.
pub struct Consent<A> {
    pub facts: Facts,
    pub yes: Yes<A>,
    pub no: A,
}

/// Everything that waits in a [`crate::prompt_park::PromptPark`] says whether it is a question to
/// the user, so that a new one cannot be forgotten here.
pub trait Parked<A> {
    /// `None` only for something the user is not asked.
    fn consent(&self) -> Option<Consent<A>>;

    /// Whether whoever asks gives up after the time the park was made with. A question to the user
    /// has no such end of its own (FR-032): it ends with its asker.
    fn asker_gives_up(&self) -> bool {
        false
    }
}

/// Event that tells the window the id of a question that closed, however that happened.
pub const EVENT_QUESTION_CLOSED: &str = "consent-question-closed";

/// What became of a decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decided {
    /// It is the answer.
    Taken,
    /// The question was answered before, or nobody asks any more.
    TooLate,
    /// The question stays open until the user says this too.
    Needs(Missing),
}

/// Hands the user's yes or no to the asking module; `false` when it was answered before.
pub type Decide = Box<dyn FnOnce(bool) -> bool + Send>;

struct Entry {
    id: String,
    facts: Facts,
    missing: Option<Missing>,
    /// Gone once it was used.
    decide: Option<Decide>,
}

/// An open question, as a reader of the register sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenQuestion {
    pub id: String,
    pub facts: Facts,
    /// What a yes needs beside it.
    pub missing: Option<Missing>,
}

/// Hears the id of every question that closed.
pub type ClosedNotice = Arc<dyn Fn(&str) + Send + Sync>;

struct Inner {
    /// The oldest first.
    entries: Mutex<Vec<Entry>>,
    /// How many are open.
    open: watch::Sender<usize>,
    closed: Mutex<Option<ClosedNotice>>,
    /// How many questions and dialogs that name passwords ever came up.
    with_passwords: AtomicU64,
    /// Dialogs on the screen that can show passwords, with or without an open question.
    shown_with_passwords: AtomicUsize,
    /// When the last of them closed.
    passwords_closed: Mutex<Option<Instant>>,
}

/// The open questions. Cheap to clone.
#[derive(Clone)]
pub struct ConsentRegister(Arc<Inner>);

impl Default for ConsentRegister {
    fn default() -> Self {
        Self(Arc::new(Inner {
            entries: Mutex::new(Vec::new()),
            open: watch::Sender::new(0),
            closed: Mutex::new(None),
            with_passwords: AtomicU64::new(0),
            shown_with_passwords: AtomicUsize::new(0),
            passwords_closed: Mutex::new(None),
        }))
    }
}

static REGISTER: LazyLock<ConsentRegister> = LazyLock::new(ConsentRegister::default);

/// The register of this process.
pub fn register() -> &'static ConsentRegister {
    &REGISTER
}

impl ConsentRegister {
    /// Enters a question. It is open until the ticket is dropped, so it ends with whoever asks.
    #[must_use = "the question closes with the ticket"]
    pub fn enter(
        &self,
        id: &str,
        facts: Facts,
        missing: Option<Missing>,
        decide: Decide,
    ) -> OpenTicket {
        let names = facts.names_passwords();
        self.change(|entries| {
            entries.push(Entry {
                id: id.to_owned(),
                facts,
                missing,
                decide: Some(decide),
            });
            // After the push: who reads the new count also finds the question.
            if names {
                self.0.with_passwords.fetch_add(1, Ordering::SeqCst);
            }
        });
        OpenTicket {
            register: self.clone(),
            id: id.to_owned(),
        }
    }

    /// The open questions, the oldest first.
    pub fn questions(&self) -> Vec<OpenQuestion> {
        lock_or_recover(&self.0.entries)
            .iter()
            .map(|entry| OpenQuestion {
                id: entry.id.clone(),
                facts: entry.facts.clone(),
                missing: entry.missing,
            })
            .collect()
    }

    /// For a dialog that stays on the screen longer than its questions are open.
    #[must_use = "the dialog counts until the guard is dropped"]
    pub fn shows_passwords(&self) -> ShownDialog {
        self.0.shown_with_passwords.fetch_add(1, Ordering::SeqCst);
        self.0.with_passwords.fetch_add(1, Ordering::SeqCst);
        ShownDialog(self.clone())
    }

    /// Whether the window of an open question or dialog can show data of the password manager.
    pub fn names_passwords(&self) -> bool {
        self.0.shown_with_passwords.load(Ordering::SeqCst) > 0
            || lock_or_recover(&self.0.entries)
                .iter()
                .any(|entry| entry.facts.names_passwords())
            || lock_or_recover(&self.0.passwords_closed)
                .is_some_and(|at| at.elapsed() < PASSWORDS_LINGER)
    }

    fn passwords_closed(&self) {
        *lock_or_recover(&self.0.passwords_closed) = Some(Instant::now());
    }

    /// How many such questions and dialogs ever came up: who compares two readings also sees one that
    /// closed in between.
    pub fn password_questions(&self) -> u64 {
        self.0.with_passwords.load(Ordering::SeqCst)
    }

    pub fn is_open(&self) -> bool {
        !lock_or_recover(&self.0.entries).is_empty()
    }

    /// Tells how many are open, on every change.
    pub fn changes(&self) -> watch::Receiver<usize> {
        self.0.open.subscribe()
    }

    /// The user's yes or no. The first answer counts, wherever it comes from. A no always does.
    pub fn decide(&self, id: &str, yes: bool) -> Decided {
        let decide = {
            let mut entries = lock_or_recover(&self.0.entries);
            let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) else {
                return Decided::TooLate;
            };
            if entry.decide.is_none() {
                return Decided::TooLate;
            }
            if let (true, Some(missing)) = (yes, entry.missing) {
                return Decided::Needs(missing);
            }
            entry.decide.take()
        };
        // Outside the lock: it runs code of the asking module.
        if decide.is_some_and(|decide| decide(yes)) {
            Decided::Taken
        } else {
            Decided::TooLate
        }
    }

    /// Set from `setup()`, so that the window takes away what nobody waits for any more.
    pub fn on_closed(&self, notice: ClosedNotice) {
        *lock_or_recover(&self.0.closed) = Some(notice);
    }

    /// Closes a question that was answered or ended elsewhere, before its ticket is dropped.
    pub(crate) fn close(&self, id: &str) {
        let mut closed = false;
        self.change(|entries| {
            let before = entries.len();
            if entries
                .iter()
                .any(|entry| entry.id == id && entry.facts.names_passwords())
            {
                // Before it is gone, so that no reader sees neither.
                self.passwords_closed();
            }
            entries.retain(|entry| entry.id != id);
            closed = entries.len() < before;
        });
        if !closed {
            return;
        }
        self.notify_closed(id);
    }

    pub(crate) fn notify_closed(&self, id: &str) {
        // Outside the locks: it runs code of the window.
        let notice = lock_or_recover(&self.0.closed).clone();
        if let Some(notice) = notice {
            notice(id);
        }
    }

    fn change(&self, change: impl FnOnce(&mut Vec<Entry>)) {
        let mut entries = lock_or_recover(&self.0.entries);
        change(&mut entries);
        // Under the lock, so that the counts arrive in their order.
        self.0.open.send_replace(entries.len());
    }
}

/// Counts a dialog that can show passwords; dropping it ends that.
pub struct ShownDialog(ConsentRegister);

impl Drop for ShownDialog {
    fn drop(&mut self) {
        // Before the count falls, so that no reader sees neither.
        self.0.passwords_closed();
        (self.0)
            .0
            .shown_with_passwords
            .fetch_sub(1, Ordering::SeqCst);
    }
}

/// Keeps a question open; dropping it closes the question.
pub struct OpenTicket {
    register: ConsentRegister,
    id: String,
}

impl Drop for OpenTicket {
    fn drop(&mut self) {
        self.register.close(&self.id);
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
#[path = "questions_tests.rs"]
mod questions_tests;
