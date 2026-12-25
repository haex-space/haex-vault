//! The driver's [`Ports`] as the app carries them out: tones, listening, barge-in, chat turns, speaking and the transcript.

use super::super::driver::{Input, Note, Ports, StateWire};
use super::super::listen::{self, Start};
use super::super::tones::{self, ToneId};
use super::super::turn::{self, Started, VoiceTurn};
use super::{
    error_payload, unix_ms, Msg, NoteWrite, RealPorts, RunningTurn, EVENT_ERROR, EVENT_STATE,
};
use crate::chat::approvals;
use crate::chat::choices::{self, ChoiceAnswer};
use crate::chat::session::ChatState;
use crate::chat::tools::ApprovalDecision;
use crate::error::HaexError;
use crate::storage::voice_transcript::{EntryKind, NewEntry, Outcome};
use crate::tts::{self};
use crate::voice::VoiceState;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tauri::{Emitter, Manager};
use uuid::Uuid;

impl Ports for RealPorts {
    fn tone(&mut self, tone: ToneId) -> Duration {
        let Some(audio) = &self.audio else {
            return Duration::ZERO;
        };
        tones::play(&self.app, audio.stream.mixer(), tone, audio.tones_enabled)
    }

    fn listen(&mut self, id: u64) {
        self.listen_from(id, Start::Now);
    }

    fn listen_after_barge_in(&mut self, id: u64) {
        self.listen_from(id, Start::OnTrigger);
    }

    fn watch_barge_in(&mut self, id: u64) {
        self.stop_watching();
        let Some(audio) = &self.audio else {
            return;
        };
        let inbox = self.inbox.clone();
        match listen::watch_barge_in(
            &self.gate,
            &audio.stream,
            &audio.vad_model,
            Arc::clone(&audio.speakers),
            Box::new(move || {
                let _ = inbox.send(Msg::Input(Input::BargeIn { watcher: id }));
            }),
        ) {
            Ok(watching) => self.watching = Some(watching),
            Err(error) => self.report_error(&HaexError::SpeechFailed {
                reason: format!("watch for barge-in: {error}"),
            }),
        }
    }

    fn stop_watching(&mut self) {
        self.watching = None;
    }

    fn watch_wake_word(&mut self, id: u64) {
        self.stop_wake_word();
        let Some(audio) = &self.audio else {
            return;
        };
        let Some(models) = audio.wake.clone() else {
            return;
        };
        let inbox = self.inbox.clone();
        match listen::watch_wake_word(
            &self.gate,
            &audio.stream,
            &audio.vad_model,
            models,
            audio.wake_rule,
            Box::new(move || {
                let _ = inbox.send(Msg::Input(Input::WakeWord { watcher: id }));
            }),
        ) {
            Ok(watching) => self.wake_watching = Some(watching),
            Err(error) => self.report_error(&HaexError::SpeechFailed {
                reason: format!("wait for the wake word: {error}"),
            }),
        }
    }

    fn stop_wake_word(&mut self) {
        self.wake_watching = None;
    }

    fn stop_listening(&mut self) {
        if let Some((_, stop)) = self.listening.take() {
            stop.cancel();
        }
    }

    fn start_turn(
        &mut self,
        round: u64,
        thread_id: Option<Uuid>,
        text: String,
        delegate_notice_due: bool,
    ) {
        let cancel = self.gate.token().child_token();
        let abort_requested = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let chat_turn = Arc::new(Mutex::new(None));
        self.turn = Some(RunningTurn {
            round,
            cancel: cancel.clone(),
            abort_requested: Arc::clone(&abort_requested),
            chat_turn: Arc::clone(&chat_turn),
        });
        let app = self.app.clone();
        let inbox = self.inbox.clone();
        let chat_round = Arc::clone(&self.chat_round);
        let requested = Arc::clone(&abort_requested);
        let round_cancel = cancel.clone();
        let turn = VoiceTurn {
            thread_id,
            text,
            language: self.language.clone(),
            clock: self.clock,
            delegate_notice_due,
            cancel,
        };
        let sink_inbox = inbox.clone();
        let sink: turn::Sink = Arc::new(move |output| {
            let _ = sink_inbox.send(Msg::Input(Input::Turn { round, output }));
        });
        let spawned = self.gate.spawn(async move {
            match turn::start(&app, turn, sink).await {
                Ok(Started::Running(started)) => {
                    *chat_turn.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(started.assistant_message_id);
                    chat_round.store(round, Ordering::Release);
                    // End can arrive after chat::start_turn creates its generation but before
                    // this task publishes that fact to the actor. In that window abort_turn
                    // cancels the VoiceTurn token but does not yet know the chat turn to stop.
                    // Recheck here, claiming the abort once across both paths.
                    if round_cancel.is_cancelled()
                        && requested
                            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                            .is_ok()
                    {
                        app.state::<ChatState>()
                            .abort_turn_by_id(started.assistant_message_id);
                    }
                }
                Ok(Started::GaveUp | Started::Cancelled) => {}
                Err(error) => {
                    log::warn!("assistant: the round could not start: {error}");
                    let _ = app.emit(EVENT_ERROR, error_payload(&error));
                    let _ = inbox.send(Msg::Input(Input::TurnFailed { round }));
                }
            }
        });
        if let Err(error) = spawned {
            self.report_error(&error);
            let _ = self.inbox.send(Msg::Input(Input::TurnFailed { round }));
        }
    }

    fn decide(&mut self, id: &str, allow: bool) {
        let decision = if allow {
            ApprovalDecision::Allow
        } else {
            ApprovalDecision::Deny
        };
        let decided = Uuid::parse_str(id)
            .map_err(|error| HaexError::InvalidInput {
                reason: format!("approval id {id}: {error}"),
            })
            .and_then(|id| approvals::decide(&self.app, id, decision));
        if let Err(error) = decided {
            // A window was faster, or the turn is over.
            log::warn!("assistant: a spoken decision came too late: {error}");
        }
    }

    fn answer_choice(&mut self, id: &str, answer: ChoiceAnswer) {
        let answered = Uuid::parse_str(id)
            .map_err(|error| HaexError::InvalidInput {
                reason: format!("choice id {id}: {error}"),
            })
            .and_then(|id| choices::answer(&self.app, id, answer));
        if let Err(error) = answered {
            // A window was faster, or the turn is over.
            log::warn!("assistant: a spoken choice came too late: {error}");
        }
    }

    fn settle_question(&mut self, id: String, outcome: Outcome) {
        let _ = self.notes.send(NoteWrite::Settle {
            ref_id: id,
            outcome,
        });
    }

    fn abort_turn(&mut self) {
        let Some(turn) = self.turn.take() else {
            return;
        };
        turn.cancel.cancel();
        if self.chat_round.load(Ordering::Acquire) == turn.round
            && turn
                .abort_requested
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            let started = *turn.chat_turn.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(chat_turn) = started {
                self.app.state::<ChatState>().abort_turn_by_id(chat_turn);
            }
        }
    }

    fn say(&mut self, text: String) -> u64 {
        self.say_with(text, false)
    }

    fn say_answer(&mut self, text: String) -> u64 {
        self.say_with(text, true)
    }

    fn finish_answer(&mut self) {
        if let Some(audio) = self.audio.as_mut() {
            audio.speaker.finish_answer();
            audio.passage.reset();
        }
    }

    fn stop_output(&mut self) {
        if let Some(audio) = &self.audio {
            audio.speaker.stop();
        }
    }

    fn stop_ticket(&mut self, ticket: u64) {
        if let Some(audio) = &self.audio {
            audio.speaker.stop_ticket(ticket);
        }
    }

    fn publish(&mut self, state: &StateWire) {
        *self.shared.lock().unwrap_or_else(PoisonError::into_inner) = Some(state.clone());
        let _ = self.app.emit(EVENT_STATE, state);
    }

    fn record(&mut self, thread_id: Uuid, note: Note) {
        // The answer is over and every sentence of it sounded or was stopped: store how fast it
        // was spoken (spec 081 FR-007, FR-011).
        if note.kind == EntryKind::Answer {
            if let Some(audio) = &self.audio {
                let app = self.app.clone();
                let language = self.language.clone();
                let answers = audio
                    .meters
                    .iter()
                    .map(|(meter, model)| (Arc::clone(meter), meter.take_answer(), *model))
                    .filter(|(_, sentences, _)| !sentences.is_empty())
                    .collect::<Vec<_>>();
                let spawned = self.gate.spawn(async move {
                    for (meter, sentences, model) in answers {
                        tts::commands::answer_spoken(&app, meter, sentences, model, &language)
                            .await;
                    }
                });
                if let Err(error) = spawned {
                    log::warn!("assistant: store the speech speed: {error}");
                }
            }
        }
        let _ = self.notes.send(NoteWrite::Append(NewEntry {
            thread_id,
            spoken_at: unix_ms(note.at),
            speaker: note.speaker,
            kind: note.kind,
            text: note.text,
            spoken_until: note.spoken_until,
            outcome: note.outcome,
            ref_id: note.ref_id,
        }));
    }

    fn close_audio(&mut self) {
        self.stop_listening();
        self.watching = None;
        self.wake_watching = None;
        if let Some(audio) = self.audio.take() {
            audio.speaker.stop();
            self.app.state::<VoiceState>().audio_stream().stop();
            audio.stream.stop();
        }
    }
}
