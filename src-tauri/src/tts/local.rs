//! Local synthesis (spec 066 T023, research R8): Pocket TTS through sherpa-onnx, one sentence at a
//! time on a dedicated thread, straight into the assistant's mixer.
//!
//! Pocket has no built-in voices: every call gets a short reference recording, whose embedding
//! sherpa keeps in a cache. The assistant cuts answers into sentences itself (FR-022), because
//! sherpa reports progress only at the end of a sentence; so stopping takes effect before the next
//! sentence, and [`Speaker::stop`] also drops what the mixer still holds.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use crate::vault_gate::VaultGate;

use super::TtsError;
use super::check::SpeechShare;
use super::speed::Meter;

pub use super::{RATE_DEFAULT, RATE_MAX, RATE_MIN};

mod pocket;
mod speech_out;
mod worker;

pub use pocket::{PocketModel, speakable_text};
pub use speech_out::SpeechOut;
use speech_out::feed_speech;
use worker::{Held, Job, PlaybackBatch, Worker};

/// Reference embeddings sherpa keeps, one per voice used recently.
const VOICE_CACHE: i32 = 8;
/// Pocket's sampling temperature when a catalog entry names none: what the spike measured (spec
/// 066). Entries carry their own since spec 081 FR-015.
const TEMPERATURE: &str = "0.7";
/// The longest reference sherpa reads, in seconds: the whole of every reference
/// ([`super::clone::MAX_REFERENCE_SECS`]; the built-in voices are 8–15 s).
pub(crate) const MAX_REFERENCE_LEN: &str = "30";
/// How often the worker looks for a close while it waits.
const POLL: Duration = Duration::from_millis(50);
/// The device still plays its own buffer after the mixer handed a sentence on; a sentence counts
/// as played this much after its samples ran out.
const PLAYOUT: Duration = Duration::from_millis(150);

/// A voice's reference recording, mono at any rate, and the language the voice speaks.
pub struct Reference {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    /// The voice's language; a model that speaks several (Qwen3-TTS, spec 081) speaks in it.
    pub language: String,
}

/// Something that turns one sentence into mono samples at [`Engine::sample_rate`].
pub trait Engine: Send + Sync {
    fn sample_rate(&self) -> u32;
    fn generate(&self, text: &str, reference: &Reference, rate: f32) -> Result<Vec<f32>, TtsError>;

    /// The most words one call should speak; the speaker splits longer sentences into parts
    /// (spec 081 FR-010). `None`: whole sentences.
    fn part_words(&self) -> Option<usize> {
        None
    }

    /// How the log names this model, for a failed part (spec 081 FR-010a): its catalog id and
    /// where it runs.
    fn log_name(&self) -> String {
        "a speech model".to_owned()
    }

    /// Where this model computes; it waits while the local chat model computes there (spec 081
    /// FR-016). Pocket TTS runs on the processor.
    fn compute_unit(&self) -> crate::compute::Unit {
        crate::compute::Unit::Processor
    }

    /// Speaks one part whose `words` are already written out (`tts::spoken`) in
    /// `reference.language` (spec 081 FR-010). `attempt` is 0 for the first try of these words; a
    /// retry passes 1, 2, … so a model that samples draws differently (FR-010a). Gives up, returning
    /// nothing, once `cancelled` says so; an engine that cannot stop inside a call checks it only
    /// before it starts.
    fn speak_part(
        &self,
        words: &str,
        reference: &Reference,
        rate: f32,
        attempt: u32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<f32>, TtsError> {
        let _ = attempt;
        if cancelled() {
            return Ok(Vec::new());
        }
        self.generate(words, reference, rate)
    }
}

/// One sentence to speak.
pub struct Sentence {
    pub text: String,
    pub engine: Arc<dyn Engine>,
    pub reference: Arc<Reference>,
    pub rate: f32,
    /// Speaks a part the engine failed twice on: the language's Pocket model while Qwen3-TTS
    /// speaks (spec 081 FR-010a).
    pub reserve: Option<Arc<dyn Engine>>,
    /// Finds parts that are silence or noise (spec 081 FR-010a).
    pub speech: Option<Arc<dyn SpeechShare>>,
    /// Measures how fast the engine speaks (spec 081 FR-007).
    pub meter: Option<Arc<Meter>>,
    /// Emits the selected model's fallback notice when Pocket speaks a failed part.
    pub reserve_notice: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The sentence is in another language than its voice (spec 066 FR-022d): the speaker asks
    /// for that language's voice and speaks with it when there is one.
    pub passage: Option<Passage>,
}

/// The language of a sentence and where its voice comes from (spec 066 FR-022d).
#[derive(Clone)]
pub struct Passage {
    pub language: String,
    pub voices: Arc<dyn LanguageVoices>,
}

/// What speaks a language: its speech model, reserve, voice and speech check.
pub struct LanguageVoice {
    pub engine: Arc<dyn Engine>,
    pub reserve: Option<Arc<dyn Engine>>,
    pub reference: Arc<Reference>,
    pub speech: Option<Arc<dyn SpeechShare>>,
}

/// Finds the voice of a language for a passage; called on the speaker's thread, may block while a
/// speech model loads.
pub trait LanguageVoices: Send + Sync {
    /// `None` when nothing speaks `language` on this device (no speech model downloaded): the
    /// sentence is spoken with its own voice then.
    fn voice(&self, language: &str) -> Option<Arc<LanguageVoice>>;
}

/// Whether an answer may start playing (spec 081 FR-017): with `ratio` seconds of computing per
/// second of speech, a model that keeps up starts with its first computed sentence. A slower one
/// waits until the whole answer is written (`answer_known`: its end marker is queued), since text the
/// chat model has not written yet cannot be computed in advance; then what is still to be computed
/// (`remaining_chars`, estimated at the pace of the sentences held so far) is ready before the held
/// audio has played once the held audio is at least `ratio - 1` times as long as the rest.
pub(crate) fn may_start(
    ratio: f64,
    held_secs: f64,
    held_chars: usize,
    remaining_chars: usize,
    answer_known: bool,
) -> bool {
    // Everything of the answer is computed.
    if answer_known && remaining_chars == 0 {
        return true;
    }
    if held_chars == 0 {
        return false;
    }
    if ratio <= 1.0 {
        return true;
    }
    // The chat model may still be writing: the rest is unknown, so it may be longer than any
    // amount held so far.
    if !answer_known {
        return false;
    }
    let remaining_secs = held_secs / held_chars as f64 * remaining_chars as f64;
    held_secs >= (ratio - 1.0) * remaining_secs
}

/// The ratio an answer is held by (FR-017): the stored measurement, else the computing time per
/// second of speech of the sentences of this answer computed so far; `None` before any audio.
fn hold_ratio(stored: Option<f64>, held: &[Held]) -> Option<f64> {
    stored.or_else(|| {
        let (compute, audio) = held.iter().fold((0.0, 0.0), |(c, a), h| {
            (c + h.compute_secs, a + h.audio_secs)
        });
        (audio > 0.0).then(|| compute / audio)
    })
}

/// Told the ticket of every sentence once it has sounded, was skipped by a stop or failed, in the
/// order [`Speaker::speak`] handed the tickets out.
pub type Played = Arc<dyn Fn(u64) + Send + Sync>;

/// Speaks sentences in order on its own thread. Dropping it ends the thread after the sentence
/// in progress; a vault close ends it too.
pub struct Speaker {
    jobs: Sender<Job>,
    generation: Arc<AtomicU64>,
    tickets: AtomicU64,
    out: Arc<dyn SpeechOut>,
    ended: Arc<AtomicBool>,
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::Release);
    }
}

impl Speaker {
    pub fn start(gate: &VaultGate, out: Arc<dyn SpeechOut>) -> Result<Self, TtsError> {
        Self::start_reporting(gate, out, Arc::new(|_| {}))
    }

    /// Like [`start`](Self::start), and tells `played` when each sentence is over, so the
    /// assistant knows when haex has finished speaking (it listens only then).
    pub fn start_reporting(
        gate: &VaultGate,
        out: Arc<dyn SpeechOut>,
        played: Played,
    ) -> Result<Self, TtsError> {
        let (jobs, queue) = mpsc::channel();
        let (playback, playback_queue) = mpsc::channel();
        let (playback_failed, failed_queue) = mpsc::channel();
        let generation = Arc::new(AtomicU64::new(0));
        let ended = Arc::new(AtomicBool::new(false));
        let playback_generation = Arc::clone(&generation);
        let playback_out = Arc::clone(&out);
        let playback_closing = gate.token();
        gate.spawn_blocking(move || {
            feed_speech(
                playback_queue,
                playback_out,
                playback_generation,
                playback_closing,
                playback_failed,
            )
        })
        .map_err(|_| TtsError::Unavailable {
            reason: "the vault is closing".to_owned(),
        })?;
        let worker = Worker {
            queue,
            playback,
            playback_failures: failed_queue,
            generation: Arc::clone(&generation),
            out: Arc::clone(&out),
            closing: gate.token(),
            ended: Arc::clone(&ended),
            played,
            sounding: VecDeque::new(),
            sounds_until: Instant::now(),
            sounds_generation: 0,
            pending: VecDeque::new(),
            held: Vec::new(),
            holding: None,
            answer_generation: None,
        };
        gate.spawn_blocking(move || worker.run())
            .map_err(|_| TtsError::Unavailable {
                reason: "the vault is closing".to_owned(),
            })?;
        Ok(Self {
            jobs,
            generation,
            tickets: AtomicU64::new(0),
            out,
            ended,
        })
    }

    /// Queues `sentence` behind the ones already queued. Returns its ticket: 1 for the first
    /// sentence of this speaker, one more for every further one.
    pub fn speak(&self, sentence: Sentence) -> u64 {
        let generation = self.generation.load(Ordering::Acquire);
        let ticket = self.tickets.fetch_add(1, Ordering::AcqRel) + 1;
        // A send fails only once the worker has ended (vault closing); nothing to speak then.
        let _ = self.jobs.send(Job {
            generation,
            ticket,
            sentence: Some(sentence),
        });
        ticket
    }

    /// Marks the end of the current answer after its sentences have been queued.
    pub fn finish_answer(&self) {
        let generation = self.generation.load(Ordering::Acquire);
        let _ = self.jobs.send(Job {
            generation,
            ticket: 0,
            sentence: None,
        });
    }

    /// Silences speech: what the mixer holds is dropped at once, queued sentences are skipped, and
    /// the sentence being synthesized is thrown away when it is ready.
    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.out.mixer().stop_speech();
    }

    /// Drops one queued sentence without stopping earlier sentences in the mixer.
    pub fn stop_ticket(&self, ticket: u64) {
        self.out.mixer().stop_speech_ticket(ticket);
    }
}
