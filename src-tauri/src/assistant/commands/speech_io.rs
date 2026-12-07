//! The real ports' work on speech: transcribing an utterance, applying a speech model, starting a listener and queueing text to say.

use super::super::driver::{Input, Ports};
use super::super::listen::{self, Start};
use super::super::vad::Utterance;
use super::{error_payload, make_fallback_notice, Msg, RealPorts, EVENT_ERROR};
use crate::error::{HaexError, Result};
use crate::tts::local::{Passage, Sentence};
use crate::tts::{self};
use std::sync::Arc;
use std::time::Duration;
use tauri::Emitter;
use tokio_util::sync::CancellationToken;

impl RealPorts {
    pub(super) fn report_error(&self, error: &HaexError) {
        log::warn!("assistant: {error}");
        let _ = self.app.emit(EVENT_ERROR, error_payload(error));
    }

    /// Transcribes an utterance of `listener` and hands the text back to the driver.
    pub(super) fn transcribe(&self, listener: u64, utterance: Utterance) {
        let app = self.app.clone();
        let inbox = self.inbox.clone();
        let language = self.language.clone();
        let Some(audio) = self.audio.as_ref() else {
            return;
        };
        let speakers = Arc::clone(&audio.speakers);
        let blocking = self.gate.clone();
        let spawned = self.gate.spawn(async move {
            // Someone not enrolled changes nothing (FR-016a): no request, no stop word, no
            // answer; the listener goes on.
            let samples = utterance.samples.clone();
            let admitted = match blocking.spawn_blocking(move || speakers.admits(&samples)) {
                Ok(task) => task.await.unwrap_or(false),
                Err(_) => return,
            };
            if !admitted {
                log::info!("assistant: an utterance of a voice not enrolled was ignored");
                return;
            }
            let text = match listen::transcribe(&app, utterance, &language).await {
                Ok(text) => text,
                Err(error) => {
                    log::warn!("assistant: transcription failed: {error}");
                    String::new()
                }
            };
            let _ = inbox.send(Msg::Input(Input::Heard { listener, text }));
        });
        if let Err(error) = spawned {
            self.report_error(&error);
        }
    }

    /// Applies a saved model choice to the next sentence in an open conversation.
    pub(super) async fn refresh_speech_model(&mut self, language: &str) -> Result<()> {
        if self.audio.is_none() || self.language != language {
            return Ok(());
        }
        let app = self.app.clone();
        let (resolved, engines) = tts::commands::load_installed(&app, &self.gate, language).await?;
        let entry = resolved.speaking;
        let Some(audio) = self.audio.as_mut() else {
            return Ok(());
        };
        let chosen = resolved.chosen;
        if let Some(chosen) = chosen {
            let notify = make_fallback_notice(&app, chosen, &audio.fallback_sent);
            let reason = if engines.load_failed {
                Some(tts::commands::FallbackReason::LoadFailed)
            } else if chosen.id != entry.id {
                Some(tts::commands::FallbackReason::NotInstalled)
            } else {
                None
            };
            if let Some(reason) = reason {
                notify(reason);
            }
        }
        if !audio
            .meters
            .iter()
            .any(|(_, model)| model.id == engines.entry.id)
        {
            let meter = Arc::new(tts::speed::Meter::new(&engines.dir, "cpu"));
            audio.meters.push((meter, engines.entry));
        }
        audio.model = engines.entry;
        audio.engine = engines.engine;
        audio.reserve = engines.reserve;
        audio.speech = audio
            .engine
            .part_words()
            .map(|_| Arc::new(tts::check::Level) as Arc<dyn tts::check::SpeechShare>);
        Ok(())
    }

    /// Starts listener `id` from `start` (FR-016: after a barge-in with what was said just before).
    pub(super) fn listen_from(&mut self, id: u64, start: Start) {
        self.stop_listening();
        let Some(audio) = &self.audio else {
            return;
        };
        let listening = match listen::listen(
            &self.gate,
            &audio.stream,
            &audio.vad_model,
            audio.pause_ms,
            start,
        ) {
            Ok(listening) => listening,
            Err(error) => {
                self.report_error(&HaexError::SpeechFailed {
                    reason: format!("listen: {error}"),
                });
                return;
            }
        };
        let stop = CancellationToken::new();
        let stopped = stop.clone();
        let inbox = self.inbox.clone();
        // Hands each utterance to the driver; dropping `listening` stops the pause detection.
        let spawned = self.gate.spawn_blocking(move || loop {
            if stopped.is_cancelled() {
                return;
            }
            match listening
                .utterances()
                .recv_timeout(Duration::from_millis(50))
            {
                Ok(utterance) => {
                    if inbox
                        .send(Msg::Utterance {
                            listener: id,
                            utterance,
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
        });
        match spawned {
            Ok(_) => self.listening = Some((id, stop)),
            Err(error) => self.report_error(&error),
        }
    }

    /// Queues `text`; the meter hears the sentences of answers only (spec 081 FR-007).
    pub(super) fn say_with(&mut self, text: String, answer: bool) -> u64 {
        let Some(audio) = self.audio.as_mut() else {
            return 0;
        };
        // An answer may quote a passage in another language (FR-022d); haex's own lines stay in
        // the conversation's language.
        let passage = answer.then(|| Passage {
            language: audio.passage.of(&text).to_owned(),
            voices: Arc::clone(&audio.other_voices),
        });
        audio.speaker.speak(Sentence {
            text,
            engine: Arc::clone(&audio.engine),
            reference: Arc::clone(&audio.reference),
            rate: audio.rate,
            reserve: audio.reserve.clone(),
            speech: audio.speech.clone(),
            meter: if answer {
                audio
                    .meters
                    .iter()
                    .find(|(_, model)| model.id == audio.model.id)
                    .map(|(meter, _)| Arc::clone(meter))
            } else {
                None
            },
            reserve_notice: audio.engine.part_words().map(|_| {
                let app = self.app.clone();
                let chosen = audio.model;
                let sent = Arc::clone(&audio.fallback_sent);
                Arc::new(move || {
                    make_fallback_notice(&app, chosen, &sent)(
                        tts::commands::FallbackReason::PartFailed,
                    );
                }) as Arc<dyn Fn() + Send + Sync>
            }),
            passage,
        })
    }
}
