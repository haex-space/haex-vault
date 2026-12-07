//! The hint for a faster speech model and the notice that Pocket TTS speaks instead (spec 081).

use super::super::catalog::TtsCatalogEntry;
use super::super::files;
use super::reserve_needed;
use crate::error::Result;
use crate::state::AppState;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

/// Event when a slow speech model could make way for a faster one (spec 081 FR-011).
pub const EVENT_SPEECH_MODEL_HINT: &str = "tts-speech-model-hint";

/// Event when Pocket TTS speaks instead of the chosen model (spec 081 contracts).
pub const EVENT_SPEECH_MODEL_FALLBACK: &str = "tts-speech-model-fallback";

/// Device preference that silences the hint for good (spec 081 data-model.md).
pub const PREF_SPEECH_MODEL_HINT: &str = "assistant.speechModelHint";

/// Payload of [`EVENT_SPEECH_MODEL_HINT`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechModelHint {
    pub language: String,
    pub slow_model_id: String,
    pub faster_model_id: String,
}

/// Why Pocket TTS speaks instead of the chosen model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FallbackReason {
    /// Not enough memory to load it (with the graphics card ledger, spec 081 T044).
    Memory,
    NotInstalled,
    LoadFailed,
    /// The selected model failed speech checks and the reserve spoke the part.
    PartFailed,
}

/// Payload of [`EVENT_SPEECH_MODEL_FALLBACK`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechModelFallback {
    pub reason: FallbackReason,
    pub model_id: String,
}

/// Tells the window that Pocket TTS speaks instead of `chosen`.
pub fn emit_fallback(app: &AppHandle, reason: FallbackReason, chosen: &TtsCatalogEntry) {
    let _ = app.emit(
        EVENT_SPEECH_MODEL_FALLBACK,
        SpeechModelFallback {
            reason,
            model_id: chosen.id.clone(),
        },
    );
}

/// The hint is offered at most once per app run (spec 081 T035).
pub(super) static HINT_OFFERED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Stores the speed of the answer (`sentences`, taken from the meter when the answer ended) for
/// `model` and, when the model did not keep up in the third answer in a row or later, offers the
/// language's Pocket model once (FR-011). haex never switches by itself.
pub async fn answer_spoken(
    app: &AppHandle,
    meter: std::sync::Arc<super::super::speed::Meter>,
    sentences: Vec<super::super::speed::SentenceSpeed>,
    model: &'static TtsCatalogEntry,
    language: &str,
) {
    let reached = tauri::async_runtime::spawn_blocking(move || meter.store_answer(sentences))
        .await
        .unwrap_or(false);
    if !reached {
        return;
    }
    match speech_model_hint(app, model, language).await {
        Ok(Some(hint)) => {
            let _ = app.emit(EVENT_SPEECH_MODEL_HINT, hint);
        }
        Ok(None) => {}
        Err(error) => log::warn!("speech: offer a faster speech model: {error}"),
    }
}

/// The hint for `model` in `language`, unless the language's Pocket model is the model itself,
/// is not installed, does not keep up either, the hint was dismissed, or it was offered in this
/// run already.
pub(super) async fn speech_model_hint(
    app: &AppHandle,
    model: &'static TtsCatalogEntry,
    language: &str,
) -> Result<Option<SpeechModelHint>> {
    if HINT_OFFERED.load(std::sync::atomic::Ordering::Acquire) {
        return Ok(None);
    }
    let Some(pocket) = reserve_needed(model, language)? else {
        return Ok(None);
    };
    let app_for_dir = app.clone();
    // `None`: Pocket is not (completely) here, so switching to it would fail.
    let pocket_speed = tauri::async_runtime::spawn_blocking(move || {
        let dir = files::resolve_model_dir(&app_for_dir, pocket).ok()?;
        files::is_complete_model(&dir, pocket)
            .then(|| super::super::speed::of_model(&dir, "cpu").speed())
    })
    .await
    .unwrap_or(None);
    if pocket_speed.is_none_or(|speed| speed == super::super::speed::Speed::Slow) {
        return Ok(None);
    }
    if device_pref(app, PREF_SPEECH_MODEL_HINT).await?.as_deref() == Some("dismissed") {
        return Ok(None);
    }
    if HINT_OFFERED.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return Ok(None);
    }
    Ok(Some(SpeechModelHint {
        language: language.to_owned(),
        slow_model_id: model.id.clone(),
        faster_model_id: pocket.id.clone(),
    }))
}

/// A device preference of this vault.
pub(super) async fn device_pref(app: &AppHandle, key: &str) -> Result<Option<String>> {
    let state = app.state::<AppState>();
    let db = crate::state_utils::active_database(&state)?;
    let device = crate::device::commands::resolve_vault_device_uuid(app, &db).await?;
    let key = key.to_owned();
    db.read(move |r| {
        crate::storage::preferences::get(
            r,
            crate::storage::preferences::PrefScope::Device(device),
            &key,
        )
    })
    .await
}
