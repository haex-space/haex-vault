//! The Pocket speech model: loading it and turning one sentence into samples.

use super::super::catalog::TtsCatalogEntry;
use super::super::files;
use super::super::TtsError;
use super::super::{RATE_MAX, RATE_MIN};
use super::{Engine, Reference, MAX_REFERENCE_LEN, TEMPERATURE, VOICE_CACHE};
use crate::audio::stretch::stretch;
use serde_json::json;
use sherpa_onnx::{
    GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsModelConfig,
    OfflineTtsPocketModelConfig,
};
use std::path::Path;

/// A loaded Pocket model.
pub struct PocketModel {
    pub(super) tts: OfflineTts,
    pub(super) sample_rate: u32,
    /// The language the model speaks; its sentences are written out in it (`tts::spoken`).
    pub(super) language: String,
    /// The catalog id, for the log.
    pub(super) id: String,
    /// Sampling temperature of the catalog entry (spec 081 FR-015).
    pub(super) temperature: String,
}

impl PocketModel {
    /// Loads the model of `entry` from `dir` (files as `files::files_for` names them). Takes about
    /// a second on a desktop, so callers load off the async runtime.
    pub fn load(dir: &Path, entry: &TtsCatalogEntry) -> Result<Self, TtsError> {
        let language = entry
            .languages
            .first()
            .ok_or_else(|| TtsError::Unavailable {
                reason: format!("{} names no language", entry.id),
            })?;
        let path = |name: &str| -> Result<Option<String>, TtsError> {
            dir.join(name)
                .to_str()
                .map(|p| Some(p.to_owned()))
                .ok_or_else(|| TtsError::Unavailable {
                    reason: format!("model path {} is not UTF-8", dir.display()),
                })
        };
        let config = OfflineTtsConfig {
            model: OfflineTtsModelConfig {
                pocket: OfflineTtsPocketModelConfig {
                    lm_flow: path(files::POCKET_LM_FLOW)?,
                    lm_main: path(files::POCKET_LM_MAIN)?,
                    encoder: path(files::POCKET_ENCODER)?,
                    decoder: path(files::POCKET_DECODER)?,
                    text_conditioner: path(files::POCKET_TEXT_CONDITIONER)?,
                    vocab_json: path(files::POCKET_VOCAB)?,
                    token_scores_json: path(files::POCKET_TOKEN_SCORES)?,
                    voice_embedding_cache_capacity: VOICE_CACHE,
                },
                num_threads: std::thread::available_parallelism()
                    .map(|n| n.get().min(4) as i32)
                    .unwrap_or(1),
                ..Default::default()
            },
            ..Default::default()
        };
        let tts = OfflineTts::create(&config).ok_or_else(|| TtsError::Unavailable {
            reason: format!("load the speech model in {}", dir.display()),
        })?;
        let sample_rate = u32::try_from(tts.sample_rate()).map_err(|_| TtsError::Unavailable {
            reason: "the speech model reports no sample rate".to_owned(),
        })?;
        Ok(Self {
            tts,
            sample_rate,
            language: language.clone(),
            id: entry.id.clone(),
            temperature: entry
                .temperature
                .clone()
                .unwrap_or_else(|| TEMPERATURE.to_owned()),
        })
    }
}

impl Engine for PocketModel {
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn log_name(&self) -> String {
        format!("{} on the processor", self.id)
    }

    fn generate(&self, text: &str, reference: &Reference, rate: f32) -> Result<Vec<f32>, TtsError> {
        // Numbers, times and abbreviations as words: the model reads only letters well.
        let text = super::super::spoken::spoken(&speakable_text(text), &self.language);
        self.speak_part(&text, reference, rate, 0, &|| false)
    }

    fn speak_part(
        &self,
        text: &str,
        reference: &Reference,
        rate: f32,
        _attempt: u32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<f32>, TtsError> {
        if text.is_empty() || cancelled() {
            return Ok(Vec::new());
        }
        let config = GenerationConfig {
            reference_audio: Some(reference.samples.clone()),
            reference_sample_rate: i32::try_from(reference.sample_rate).unwrap_or(i32::MAX),
            num_steps: 1,
            extra: Some(
                [
                    ("temperature".to_owned(), json!(self.temperature)),
                    // sherpa reads only the first 10 s by default and cuts mid-word; Kyutai reads
                    // up to 30 s, and every reference ends on a pause within that (`tts::clone`).
                    (
                        "max_reference_audio_len".to_owned(),
                        json!(MAX_REFERENCE_LEN),
                    ),
                ]
                .into_iter()
                .collect(),
            ),
            ..Default::default()
        };
        let audio = self
            .tts
            .generate_with_config(text, &config, None::<fn(&[f32], f32) -> bool>)
            .ok_or_else(|| TtsError::Failed {
                reason: "the speech model produced nothing".to_owned(),
            })?;
        // Pocket ignores sherpa's `speed`; the rate is applied to its output instead.
        Ok(stretch(
            audio.samples(),
            self.sample_rate,
            rate.clamp(RATE_MIN, RATE_MAX),
        ))
    }
}

/// `text` without the characters sherpa cannot take: a NUL makes it panic, other control
/// characters are read out as noise. Whitespace collapses to single spaces.
pub fn speakable_text(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
