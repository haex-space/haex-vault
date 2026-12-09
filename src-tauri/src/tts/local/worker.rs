//! The speaker's worker thread: synthesizing queued sentences, holding an answer until it can play through, and reporting playback in order.

use super::super::speaker::{speak_sentence, Voices};
use super::{hold_ratio, may_start, Played, Sentence, SpeechOut, PLAYOUT, POLL};
use crate::audio::resample::resample_linear;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

pub(super) struct Job {
    pub(super) generation: u64,
    pub(super) ticket: u64,
    /// `None` marks the end of an answer in the ordered speaker queue.
    pub(super) sentence: Option<Sentence>,
}

/// A spoken sentence kept back until the answer can play without gaps (spec 081 FR-017).
pub(super) struct Held {
    pub(super) ticket: u64,
    pub(super) generation: u64,
    pub(super) mixer_epoch: u64,
    /// At the mixer's rate.
    pub(super) samples: Vec<f32>,
    pub(super) chars: usize,
    /// How long computing it took and how long it sounds, as the meter notes it.
    pub(super) compute_secs: f64,
    pub(super) audio_secs: f64,
}

/// A synthesized batch waiting to enter the mixer. Keeping this queue separate lets the synthesis
/// worker continue while the mixer waits for room, while preserving output order.
pub(super) struct PlaybackBatch {
    pub(super) ticket: u64,
    pub(super) generation: u64,
    pub(super) mixer_epoch: u64,
    pub(super) samples: Vec<f32>,
}

pub(super) struct Worker {
    pub(super) queue: Receiver<Job>,
    pub(super) playback: Sender<PlaybackBatch>,
    pub(super) playback_failures: Receiver<(u64, u64)>,
    pub(super) generation: Arc<AtomicU64>,
    pub(super) out: Arc<dyn SpeechOut>,
    pub(super) closing: CancellationToken,
    pub(super) ended: Arc<AtomicBool>,
    pub(super) played: Played,
    /// Sentences handed to the mixer and not reported yet: ticket, generation, when it is over.
    pub(super) sounding: VecDeque<(u64, u64, Instant)>,
    /// When the last queued sentence is over, and the generation it belongs to: a stop drops
    /// what the mixer holds, so a newer generation starts from now.
    pub(super) sounds_until: Instant,
    pub(super) sounds_generation: u64,
    /// Sentences taken from the queue early, to see how much of the answer is still to come.
    pub(super) pending: VecDeque<Job>,
    /// Sentences of an answer kept back until it can play without gaps (FR-017).
    pub(super) held: Vec<Held>,
    /// While the answer is held: the stored ratio, `None` inside when the model was not measured
    /// yet (the sentences of the answer measure it then). `None` while it plays as it comes.
    pub(super) holding: Option<Option<f64>>,
    /// Keeps an answer from entering hold mode a second time after an underrun released its audio.
    /// Cleared only by that answer's end marker or a stop of its generation.
    pub(super) answer_generation: Option<u64>,
}

impl Worker {
    pub(super) fn run(mut self) {
        loop {
            self.drop_stale_held();
            self.report_playback_failures();
            self.report_played();
            if self.closing.is_cancelled() {
                return;
            }
            let job = match self.pending.pop_front() {
                Some(job) => job,
                None => match self.queue.recv_timeout(POLL) {
                    Ok(job) => job,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
            };
            if self.ended.load(Ordering::Acquire) {
                return;
            }
            if self.is_stale(&job) {
                self.drop_stale_held();
                if job.ticket != 0 {
                    self.silenced(&job);
                }
                continue;
            }
            let Some(sentence) = job.sentence.as_ref() else {
                if self.answer_generation == Some(job.generation) && self.holding.is_some() {
                    self.release();
                }
                if self.answer_generation == Some(job.generation) {
                    self.answer_generation = None;
                }
                continue;
            };
            // A new answer begins when nothing sounds or waits: a model slower than real time
            // holds it back until it can play without gaps (FR-017).
            if self.answer_generation.is_none()
                && self.held.is_empty()
                && self.holding.is_none()
                && (self.sounds_until <= Instant::now() || job.generation != self.sounds_generation)
            {
                // A model measured to keep up plays as it comes; one not measured yet is held
                // until its first sentence shows its pace.
                self.holding = sentence
                    .meter
                    .as_ref()
                    .map(|meter| meter.ratio())
                    .filter(|stored| stored.is_none_or(|ratio| ratio > 1.0));
                if self.holding.is_some() {
                    self.answer_generation = Some(job.generation);
                }
            }
            let hold = self.holding.is_some();
            let mut kept: Vec<f32> = Vec::new();
            let mixer = self.out.mixer();
            // A stop during synthesis invalidates its eventual output too, even if the feeder has
            // not started queueing it yet.
            let mixer_epoch = mixer.speech_epoch();
            let cancelled = || self.is_stale(&job) || self.closing.is_cancelled();
            // Where this sentence's sound ends: after what is queued before it, at the earliest
            // when a part is queued. Parts that come later than the audio before them ran out
            // start when they are queued.
            let mut ends = (job.generation == self.sounds_generation).then_some(self.sounds_until);
            // Speech was flushed elsewhere (a voice sample on the shared mixer): the rest of the
            // sentence is not heard either.
            let mut flushed = false;
            let spoken_parts = Mutex::new(Vec::new());
            let record_part = |part| {
                spoken_parts
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(part)
            };
            let notice = sentence.reserve_notice.as_deref();
            // A passage in another language speaks with that language's voice (FR-022d).
            let other = sentence
                .passage
                .as_ref()
                .filter(|p| p.language != sentence.reference.language)
                .and_then(|p| p.voices.voice(&p.language));
            let voices = match other.as_deref() {
                Some(other) => Voices {
                    engine: &*other.engine,
                    reserve: other.reserve.as_deref(),
                    reference: &other.reference,
                    rate: sentence.rate,
                    speech: other.speech.as_deref(),
                    reserve_notice: notice,
                    part_spoken: Some(&record_part),
                },
                None => Voices {
                    engine: &*sentence.engine,
                    reserve: sentence.reserve.as_deref(),
                    reference: &sentence.reference,
                    rate: sentence.rate,
                    speech: sentence.speech.as_deref(),
                    reserve_notice: notice,
                    part_spoken: Some(&record_part),
                },
            };
            let spoken =
                speak_sentence(voices, &sentence.text, &cancelled, &mut |samples, rate| {
                    let samples = resample_linear(samples, rate, mixer.sample_rate());
                    if hold {
                        kept.extend_from_slice(&samples);
                        return !cancelled();
                    }
                    // Playback starts once what is queued before has played, at the earliest now;
                    // waiting for room in the mixer's queue does not delay it.
                    let queued_at = Instant::now();
                    // The playback feeder waits for mixer capacity; synthesis only appends to its
                    // ordered queue and can continue while the device plays earlier batches.
                    if self
                        .playback
                        .send(PlaybackBatch {
                            ticket: job.ticket,
                            generation: job.generation,
                            mixer_epoch,
                            samples: samples.clone(),
                        })
                        .is_err()
                    {
                        flushed = !cancelled();
                        return false;
                    }
                    let length = Duration::from_secs_f64(
                        samples.len() as f64 / f64::from(mixer.sample_rate()),
                    );
                    ends = Some(ends.map_or(queued_at, |e| e.max(queued_at)) + length);
                    !cancelled()
                });
            let stopped = cancelled();
            // Cover a stop racing with the final block enqueue too. The worker has not
            // queued a newer sentence yet, so this only drops the cancelled sentence.
            if stopped {
                self.out.mixer().stop_speech();
                self.drop_stale_held();
                self.silenced(&job);
                continue;
            }
            if flushed {
                self.silenced(&job);
                continue;
            }
            // Parts queued before a failure still play, so the sentence ends with them.
            let speed = match spoken {
                Ok(speed) => speed,
                Err(error) => {
                    log::warn!("speech synthesis failed: {error}");
                    super::super::speed::SentenceSpeed {
                        parts: spoken_parts
                            .into_inner()
                            .unwrap_or_else(PoisonError::into_inner),
                    }
                }
            };
            let (compute_secs, audio_secs) = speed.sums();
            if let Some(meter) = &sentence.meter {
                meter.add_sentence(speed);
            }
            if let Some(stored) = self.holding {
                self.held.push(Held {
                    ticket: job.ticket,
                    generation: job.generation,
                    mixer_epoch,
                    samples: kept,
                    chars: sentence.text.chars().count(),
                    compute_secs,
                    audio_secs,
                });
                if self.release_due(stored) {
                    self.release();
                }
                continue;
            }
            match ends {
                Some(until) => self.sounds_until_at(&job, until),
                None => self.silenced(&job),
            }
        }
    }

    pub(super) fn is_stale(&self, job: &Job) -> bool {
        job.generation != self.generation.load(Ordering::Acquire)
    }

    /// Whether the held answer may start (FR-017): looks at what else is queued of it, through its
    /// explicit end marker. Without that marker the chat model may still be writing.
    pub(super) fn release_due(&mut self, stored: Option<f64>) -> bool {
        while let Ok(job) = self.queue.try_recv() {
            self.pending.push_back(job);
        }
        let current = self.generation.load(Ordering::Acquire);
        let mut remaining_chars = 0;
        let mut answer_known = false;
        for job in &self.pending {
            if job.generation != current {
                continue;
            }
            let Some(sentence) = job.sentence.as_ref() else {
                answer_known = true;
                break;
            };
            remaining_chars += sentence.text.chars().count();
        }
        let rate = f64::from(self.out.mixer().sample_rate().max(1));
        let held_secs = self.held.iter().map(|h| h.samples.len()).sum::<usize>() as f64 / rate;
        let held_chars = self.held.iter().map(|h| h.chars).sum();
        let Some(ratio) = hold_ratio(stored, &self.held) else {
            // Nothing sounded yet: start only once nothing else is to come.
            return answer_known && remaining_chars == 0;
        };
        may_start(ratio, held_secs, held_chars, remaining_chars, answer_known)
    }

    /// Plays the held sentences one after another; the rest of the answer plays as it comes.
    pub(super) fn release(&mut self) {
        self.holding = None;
        let rate = f64::from(self.out.mixer().sample_rate().max(1));
        for held in std::mem::take(&mut self.held) {
            let cancelled = held.generation != self.generation.load(Ordering::Acquire)
                || self.closing.is_cancelled();
            if held.samples.is_empty() || cancelled {
                self.silenced_ticket(held.ticket, held.generation);
                continue;
            }
            let queued_at = Instant::now();
            let start = if held.generation == self.sounds_generation {
                self.sounds_until.max(queued_at)
            } else {
                queued_at
            };
            let until = start + Duration::from_secs_f64(held.samples.len() as f64 / rate);
            if self
                .playback
                .send(PlaybackBatch {
                    ticket: held.ticket,
                    generation: held.generation,
                    mixer_epoch: held.mixer_epoch,
                    samples: held.samples,
                })
                .is_err()
            {
                self.silenced_ticket(held.ticket, held.generation);
                continue;
            }
            self.sounds_until_ticket(held.ticket, held.generation, until);
        }
    }

    /// A stop silences what is held: reported in order, before anything after it.
    pub(super) fn drop_stale_held(&mut self) {
        let current = self.generation.load(Ordering::Acquire);
        let stale_answer = self
            .answer_generation
            .is_some_and(|generation| generation != current);
        if !stale_answer && self.held.iter().all(|h| h.generation == current) {
            return;
        }
        for held in std::mem::take(&mut self.held) {
            self.silenced_ticket(held.ticket, held.generation);
        }
        self.holding = None;
        self.answer_generation = None;
    }

    /// Notes that `job` sounds until `until`.
    pub(super) fn sounds_until_at(&mut self, job: &Job, until: Instant) {
        self.sounds_until_ticket(job.ticket, job.generation, until);
    }

    pub(super) fn sounds_until_ticket(&mut self, ticket: u64, generation: u64, until: Instant) {
        self.sounds_generation = generation;
        self.sounds_until = until;
        self.sounding
            .push_back((ticket, generation, until + PLAYOUT));
        self.report_played();
    }

    /// A stop can invalidate audio after synthesis has moved on. End those sentences after the
    /// preceding queued audio instead of waiting out the duration of discarded samples.
    pub(super) fn report_playback_failures(&mut self) {
        while let Ok((ticket, generation)) = self.playback_failures.try_recv() {
            let Some(index) =
                self.sounding
                    .iter()
                    .position(|(queued_ticket, queued_generation, _)| {
                        *queued_ticket == ticket && *queued_generation == generation
                    })
            else {
                continue;
            };
            let until = index
                .checked_sub(1)
                .and_then(|previous| self.sounding.get(previous).map(|(_, _, until)| *until))
                .unwrap_or_else(Instant::now);
            if let Some((_, _, queued_until)) = self.sounding.get_mut(index) {
                *queued_until = until;
            }
        }
    }

    /// Notes that `job` was skipped, failed or stopped: it is over with what is queued before it.
    pub(super) fn silenced(&mut self, job: &Job) {
        self.silenced_ticket(job.ticket, job.generation);
    }

    pub(super) fn silenced_ticket(&mut self, ticket: u64, generation: u64) {
        let until = self
            .sounding
            .back()
            .map_or_else(Instant::now, |(_, _, until)| *until);
        self.sounding.push_back((ticket, generation, until));
        self.report_played();
    }

    /// Reports, in order, the sentences that are over or were silenced by a stop.
    pub(super) fn report_played(&mut self) {
        let now = Instant::now();
        let current = self.generation.load(Ordering::Acquire);
        while let Some(&(ticket, generation, until)) = self.sounding.front() {
            if until > now && generation == current {
                return;
            }
            self.sounding.pop_front();
            (self.played)(ticket);
        }
    }
}
