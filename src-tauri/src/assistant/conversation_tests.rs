//! Spec 066 T033: the conversation state machine with an injected clock: every transition of the
//! diagram in data-model.md, listening without a time limit until the user sends haex to pause
//! (operator 2026-11-02), the continuation window and mute/pause as cross states.

use std::time::{Duration, Instant};

use uuid::Uuid;

use super::conversation::{
    AssistantState, Effect, Event, Line, OpenQuestion, Phase, QuestionKind, Timing, Utterance,
    WORKING_AFTER,
};
use super::tones::ToneId;

#[path = "conversation_continuation_and_endings_tests.rs"]
mod continuation_and_endings;
#[path = "conversation_interruptions_tests.rs"]
mod interruptions;
#[path = "conversation_muting_and_closing_tests.rs"]
mod muting_and_closing;
#[path = "conversation_questions_tests.rs"]
mod questions;
#[path = "conversation_requests_while_working_tests.rs"]
mod requests_while_working;
#[path = "conversation_rounds_tests.rs"]
mod rounds;

/// A machine with the default continuation window (5 min) and a clock at `t0`.
struct Run {
    state: AssistantState,
    t0: Instant,
}

impl Run {
    fn new() -> Self {
        Self::with(Timing::default())
    }

    fn with(timing: Timing) -> Self {
        Self {
            state: AssistantState::new(timing),
            t0: Instant::now(),
        }
    }

    fn at(&self, ms: u64) -> Instant {
        self.t0 + Duration::from_millis(ms)
    }

    fn send(&mut self, event: Event, ms: u64) -> Vec<Effect> {
        let now = self.at(ms);
        self.state.handle(event, now)
    }

    fn phase(&self) -> Phase {
        self.state.phase()
    }

    /// On, woken, asked something; the round runs in `Thinking`.
    fn asking(ms: u64) -> Self {
        let mut run = Self::new();
        run.send(Event::SwitchOn, 0);
        run.send(Event::Wake, ms);
        run.send(request("Wie wird das Wetter?"), ms);
        run
    }

    /// A full round that answered and left the conversation in `FollowUp`.
    fn answered(ms: u64) -> (Self, Uuid) {
        let mut run = Self::asking(0);
        let thread = Uuid::new_v4();
        run.send(Event::ThreadStarted(thread), 10);
        run.send(Event::FirstWords, 500);
        run.send(Event::TurnEnded, 600);
        run.send(Event::OutputDone, ms);
        (run, thread)
    }
}

fn request(text: &str) -> Event {
    Event::Utterance(Utterance::Request(text.to_owned()))
}

fn question(id: &str) -> OpenQuestion {
    OpenQuestion {
        id: id.to_owned(),
        kind: QuestionKind::Approval,
        text: "Soll ich die Mail senden?".to_owned(),
        offer: None,
    }
}

/// An hour: silence this long ends nothing.
const HOUR: u64 = 3_600_000;

fn pause() -> Event {
    Event::Utterance(Utterance::End)
}
