//! Spec 066 T044: the driver carries out the conversation's decisions, listens only once haex is
//! quiet, drops what belongs to an aborted round or a stopped listener, is switched on and off by
//! one toggle, and until the wake word switches itself off after a pause (operator 2026-11-02).

use std::time::{Duration, Instant};

use uuid::Uuid;

use super::conversation::{Event, OpenQuestion, Phase, QuestionKind, Timing};
use super::driver::{echoes, Core, EchoMode, Input, Note, Ports, StateWire};
use super::phrases;
use super::tones::ToneId;
use super::turn::Output;
use crate::chat::choices::ChoiceAnswer;
use crate::storage::voice_transcript::{EntryKind, Outcome, Speaker};

#[path = "driver_barge_in_tests.rs"]
mod barge_in;
#[path = "driver_choices_tests.rs"]
mod choices;
#[path = "driver_pause_and_mute_tests.rs"]
mod pause_and_mute;
#[path = "driver_questions_and_shutdown_tests.rs"]
mod questions_and_shutdown;
#[path = "driver_requests_while_running_tests.rs"]
mod requests_while_running;
#[path = "driver_rounds_tests.rs"]
mod rounds;
#[path = "driver_transcript_tests.rs"]
mod transcript;
#[path = "driver_wake_word_tests.rs"]
mod wake_word;

const TONE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Tone(ToneId),
    Listen(u64),
    StopListening,
    StartTurn {
        round: u64,
        thread_id: Option<Uuid>,
        text: String,
        delegate_notice_due: bool,
    },
    Decide(String, bool),
    Choose(String, ChoiceAnswer),
    AbortTurn,
    Say(String),
    StopOutput,
    StopTicket(u64),
    CloseAudio,
    ListenAfterBargeIn(u64),
    Watch(u64),
    StopWatching,
    WatchWake(u64),
    StopWake,
}

#[derive(Default)]
struct Fake {
    calls: Vec<Call>,
    tickets: u64,
    published: Vec<StateWire>,
    tones_off: bool,
    notes: Vec<(Uuid, Note)>,
    /// The texts queued as sentences of an answer (`say_answer`).
    answer_sentences: Vec<String>,
    settled: Vec<(String, Outcome)>,
}

impl Ports for Fake {
    fn tone(&mut self, tone: ToneId) -> Duration {
        self.calls.push(Call::Tone(tone));
        if self.tones_off {
            Duration::ZERO
        } else {
            TONE
        }
    }
    fn listen(&mut self, id: u64) {
        self.calls.push(Call::Listen(id));
    }
    fn stop_listening(&mut self) {
        self.calls.push(Call::StopListening);
    }
    fn listen_after_barge_in(&mut self, id: u64) {
        self.calls.push(Call::ListenAfterBargeIn(id));
    }
    fn watch_barge_in(&mut self, id: u64) {
        self.calls.push(Call::Watch(id));
    }
    fn stop_watching(&mut self) {
        self.calls.push(Call::StopWatching);
    }
    fn watch_wake_word(&mut self, id: u64) {
        self.calls.push(Call::WatchWake(id));
    }
    fn stop_wake_word(&mut self) {
        self.calls.push(Call::StopWake);
    }
    fn start_turn(
        &mut self,
        round: u64,
        thread_id: Option<Uuid>,
        text: String,
        delegate_notice_due: bool,
    ) {
        self.calls.push(Call::StartTurn {
            round,
            thread_id,
            text,
            delegate_notice_due,
        });
    }
    fn decide(&mut self, id: &str, allow: bool) {
        self.calls.push(Call::Decide(id.to_owned(), allow));
    }
    fn answer_choice(&mut self, id: &str, answer: ChoiceAnswer) {
        self.calls.push(Call::Choose(id.to_owned(), answer));
    }
    fn settle_question(&mut self, id: String, outcome: Outcome) {
        self.settled.push((id, outcome));
    }
    fn abort_turn(&mut self) {
        self.calls.push(Call::AbortTurn);
    }
    fn say(&mut self, text: String) -> u64 {
        self.calls.push(Call::Say(text));
        self.tickets += 1;
        self.tickets
    }
    fn say_answer(&mut self, text: String) -> u64 {
        self.answer_sentences.push(text.clone());
        self.say(text)
    }
    fn stop_output(&mut self) {
        self.calls.push(Call::StopOutput);
    }
    fn stop_ticket(&mut self, ticket: u64) {
        self.calls.push(Call::StopTicket(ticket));
    }
    fn publish(&mut self, state: &StateWire) {
        self.published.push(state.clone());
    }
    fn close_audio(&mut self) {
        self.calls.push(Call::CloseAudio);
    }
    fn record(&mut self, thread_id: Uuid, note: Note) {
        self.notes.push((thread_id, note));
    }
}

struct Rig {
    core: Core,
    ports: Fake,
    now: Instant,
}

impl Rig {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            core: Core::new("de", Timing::default(), now),
            ports: Fake::default(),
            now,
        }
    }

    fn on(&mut self, input: Input) -> Vec<Call> {
        self.core.on(input, self.now, &mut self.ports);
        std::mem::take(&mut self.ports.calls)
    }

    /// Lets time pass up to the driver's next wakeup and ticks.
    fn wake_up(&mut self) -> Vec<Call> {
        let at = self.core.next_wakeup().expect("a wakeup is due");
        self.now = self.now.max(at);
        self.on(Input::Tick)
    }

    fn heard(&mut self, listener: u64, text: &str) -> Vec<Call> {
        self.on(Input::Heard {
            listener,
            text: text.to_owned(),
        })
    }

    fn turn(&mut self, round: u64, output: Output) -> Vec<Call> {
        self.on(Input::Turn { round, output })
    }

    fn phase(&self) -> Phase {
        self.core.state().phase()
    }

    /// The toggle on, the listening tone, and a listener once the tone has sounded; returns the
    /// listener.
    fn talk(&mut self) -> u64 {
        assert_eq!(self.on(Input::SwitchOn), [Call::Tone(ToneId::Listening)]);
        match self.wake_up().as_slice() {
            [Call::Listen(id)] => *id,
            other => panic!("expected one listener, got {other:?}"),
        }
    }
}

fn say(text: &str) -> Output {
    Output::Say(text.to_owned())
}

const FIRST: Output = Output::Event(Event::FirstWords);
const ENDED: Output = Output::Event(Event::TurnEnded);

/// Everything said has sounded; returns the listener that starts then.
fn listening(rig: &mut Rig) -> u64 {
    let said = rig.ports.tickets;
    let mut calls = rig.on(Input::Played(said));
    calls.extend(rig.wake_up());
    calls
        .iter()
        .find_map(|call| match call {
            Call::Listen(id) => Some(*id),
            _ => None,
        })
        .expect("a listener")
}

/// The notes as (thread, speaker, kind, text, spoken until).
fn notes(rig: &Rig) -> Vec<(Uuid, Speaker, EntryKind, String, Option<i64>)> {
    rig.ports
        .notes
        .iter()
        .map(|(thread, n)| {
            (
                *thread,
                n.speaker.clone(),
                n.kind.clone(),
                n.text.clone(),
                n.spoken_until,
            )
        })
        .collect()
}

/// A conversation over a stream that cancels haex's echo, haex speaking its first sentence.
fn speaking_with_barge_in() -> Rig {
    let mut rig = Rig::new();
    rig.core.set_barge_in(true);
    rig.talk();
    rig.heard(1, "Lies mir Hamlet vor");
    rig.turn(1, FIRST);
    let calls = rig.turn(1, say("Sein oder Nichtsein, das ist hier die Frage."));
    assert_eq!(
        calls,
        [Call::Say(
            "Sein oder Nichtsein, das ist hier die Frage.".to_owned()
        )]
    );
    rig
}

/// The toggle on with the wake word model installed: the mode tone, and haex waits for "Hex".
fn waiting_for_the_wake_word() -> Rig {
    let mut rig = Rig::new();
    rig.core.set_wake_word(true);
    assert_eq!(rig.on(Input::SwitchOn), [Call::Tone(ToneId::ModeOn)]);
    // The watcher starts once the mode tone has sounded.
    assert_eq!(rig.wake_up(), [Call::WatchWake(1)]);
    rig
}
