//! Which engine speaks a language on this device, and loading it with its Pocket reserve (spec 081).

use super::super::catalog::{self, TtsCatalogEntry, TtsEngine};
use super::super::choice::{self, Resolved};
#[cfg(feature = "voice")]
use super::super::files;
use super::super::TtsError;
use super::{device_pref, ensure_installed, list_installed_tts_voices};
#[cfg(feature = "voice")]
use crate::error::HaexError;
use crate::error::Result;
use crate::state::AppState;
#[cfg(feature = "voice")]
use std::path::PathBuf;
use tauri::AppHandle;
#[cfg(feature = "voice")]
use tauri::Manager;

/// Whether this build can speak with `engine` on this processor. Qwen3-TTS runs on llama.cpp, so it
/// needs the extensions ggml was built for, like a chat model (spec 070 R3).
pub(super) fn engine_enabled(engine: TtsEngine) -> bool {
    match engine {
        TtsEngine::Pocket => cfg!(feature = "voice"),
        #[cfg(feature = "voice-qwen")]
        TtsEngine::Qwen3Tts => crate::llm::llamacpp::cpu::missing_features().is_empty(),
        #[cfg(not(feature = "voice-qwen"))]
        TtsEngine::Qwen3Tts => false,
    }
}

/// Whether `engine` may speak without a choice (spec 081 FR-012): only Pocket TTS, on every
/// platform (operator 2026-11-06). The onboarding offers it, so the assistant speaks right away;
/// Qwen3-TTS (2.3 GB, slower than real time on a processor) is the person's own choice.
pub fn engine_may_default(engine: TtsEngine) -> bool {
    match engine {
        TtsEngine::Pocket => true,
        TtsEngine::Qwen3Tts => false,
    }
}

/// The device preference naming the speech model of `language` (spec 081 data-model.md).
pub fn speech_model_pref_key(language: &str) -> String {
    format!("assistant.speechModel.{language}")
}

/// What speaks a conversation or a sample (spec 081).
#[cfg(feature = "voice")]
pub(crate) struct SpeechEngines {
    pub engine: std::sync::Arc<dyn super::super::local::Engine>,
    /// The language's Pocket model while the engine speaks in parts (FR-010a).
    pub reserve: Option<std::sync::Arc<dyn super::super::local::Engine>>,
    /// The catalog entry of `engine` and its directory.
    pub entry: &'static TtsCatalogEntry,
    pub dir: PathBuf,
    /// The entry asked for did not load and the language's Pocket model speaks instead.
    pub load_failed: bool,
}

/// The engine that speaks `entry` (installed in `dir`) in `language`, and its reserve: the
/// language's Pocket model while the engine speaks in parts (spec 081 FR-010a). When `entry` does
/// not load, the language's Pocket model speaks instead (operator 2026-11-05). Never downloads;
/// [`ensure_installed_with_reserve`] does that.
#[cfg(feature = "voice")]
pub(crate) async fn load_speech_engines(
    app: &AppHandle,
    gate: &crate::vault_gate::VaultGate,
    language: &str,
    entry: &'static TtsCatalogEntry,
    dir: PathBuf,
) -> Result<SpeechEngines> {
    let voice = app.state::<crate::voice::VoiceState>();
    let engine = match voice.speech_model(entry, dir.clone(), gate).await {
        Ok(engine) => engine,
        Err(error) => {
            if reserve_needed(entry, language)?.is_some() {
                if let Some((pocket, pocket_entry, pocket_dir)) =
                    installed_pocket(app, gate, language).await?
                {
                    log::warn!(
                        "speech: {} did not load, the Pocket model of {language} speaks: {error}",
                        entry.id
                    );
                    return Ok(SpeechEngines {
                        engine: pocket,
                        reserve: None,
                        entry: pocket_entry,
                        dir: pocket_dir,
                        load_failed: true,
                    });
                }
            }
            return Err(error);
        }
    };
    let reserve = match engine.part_words() {
        Some(_) => installed_pocket(app, gate, language)
            .await?
            .map(|(pocket, _, _)| pocket),
        None => None,
    };
    Ok(SpeechEngines {
        engine,
        reserve,
        entry,
        dir,
        load_failed: false,
    })
}

/// The language's Pocket model, loaded beside the speech model, with its entry and directory;
/// `None` when it is not installed or does not load.
#[cfg(feature = "voice")]
pub(super) async fn installed_pocket(
    app: &AppHandle,
    gate: &crate::vault_gate::VaultGate,
    language: &str,
) -> Result<
    Option<(
        std::sync::Arc<dyn super::super::local::Engine>,
        &'static TtsCatalogEntry,
        PathBuf,
    )>,
> {
    let Some(entry) = catalog::pocket_for(language)? else {
        return Ok(None);
    };
    let app_for_dir = app.clone();
    let dir = tauri::async_runtime::spawn_blocking(move || {
        files::resolve_model_dir(&app_for_dir, entry)
            .ok()
            .filter(|dir| files::is_complete_model(dir, entry))
    })
    .await
    .map_err(|e| HaexError::SpeechFailed {
        reason: format!("look for the Pocket model of {language}: {e}"),
    })?;
    let Some(dir) = dir else {
        log::warn!("speech: the Pocket model of {language} is not installed");
        return Ok(None);
    };
    let voice = app.state::<crate::voice::VoiceState>();
    match voice.reserve_model(entry, dir.clone(), gate).await {
        Ok(pocket) => Ok(Some((pocket, entry, dir))),
        Err(error) => {
            log::warn!("speech: load the Pocket model of {language}: {error}");
            Ok(None)
        }
    }
}

/// Installs `entry` and the Pocket model of `language`, which is always there as the reserve
/// (spec 081 FR-010a, operator 2026-11-05).
pub(crate) async fn ensure_installed_with_reserve(
    app: &AppHandle,
    state: &AppState,
    entry: &'static TtsCatalogEntry,
    language: &str,
) -> Result<()> {
    if let Some(reserve) = reserve_needed(entry, language)? {
        ensure_installed(app, state, reserve).await?;
    }
    ensure_installed(app, state, entry).await
}

/// The Pocket model of `language` that `entry` brings as its reserve; none when `entry` is that
/// Pocket model.
pub fn reserve_needed(
    entry: &TtsCatalogEntry,
    language: &str,
) -> std::result::Result<Option<&'static TtsCatalogEntry>, TtsError> {
    Ok(catalog::pocket_for(language)?.filter(|pocket| pocket.id != entry.id))
}

/// The device preference of the speaking rate (spec 066 FR-030).
pub const PREF_SPEECH_RATE: &str = "assistant.speechRate";

/// The device preference naming the voice of `language` (spec 066 FR-029).
pub fn voice_pref_key(language: &str) -> String {
    format!("assistant.voice.{language}")
}

/// The voice chosen for `language` and the speaking rate, from the device preferences.
#[cfg(feature = "voice")]
pub(crate) async fn voice_settings(
    app: &AppHandle,
    language: &str,
) -> Result<(Option<String>, f32)> {
    let voice = device_pref(app, &voice_pref_key(language)).await?;
    let rate = device_pref(app, PREF_SPEECH_RATE)
        .await?
        .and_then(|v| v.trim().parse::<f32>().ok())
        .and_then(|v| super::super::checked_rate(v).ok())
        .unwrap_or(super::super::RATE_DEFAULT);
    Ok((voice, rate))
}

/// The speech models of `language` that speak now, as [`resolve_speech_model`] picks them, loaded:
/// the one that speaks without a download (spec 081 FR-012, FR-014) and its reserve. Never
/// downloads; a missing model is an error the settings offer the download for (FR-005).
#[cfg(feature = "voice")]
pub(crate) async fn load_installed_speech_engines(
    app: &AppHandle,
    gate: &crate::vault_gate::VaultGate,
    language: &str,
) -> Result<SpeechEngines> {
    Ok(load_installed(app, gate, language).await?.1)
}

/// [`load_installed_speech_engines`] with the resolution it started from.
#[cfg(feature = "voice")]
pub(crate) async fn load_installed(
    app: &AppHandle,
    gate: &crate::vault_gate::VaultGate,
    language: &str,
) -> Result<(Resolved, SpeechEngines)> {
    let resolved = resolve_speech_model(app, language).await?;
    let entry = resolved.speaking;
    let app_for_dir = app.clone();
    let dir = tauri::async_runtime::spawn_blocking(move || {
        files::resolve_model_dir(&app_for_dir, entry)
            .ok()
            .filter(|dir| files::is_complete_model(dir, entry))
    })
    .await
    .map_err(|e| HaexError::SpeechFailed {
        reason: format!("look for the speech model: {e}"),
    })?
    .ok_or_else(|| TtsError::Unavailable {
        reason: format!("the speech model for {language} is not downloaded"),
    })?;
    let engines = load_speech_engines(app, gate, language, entry, dir).await?;
    Ok((resolved, engines))
}

/// The speech models of `language` on this device (spec 081 `tts::choice`): the chosen one from
/// the device preference, the default, and the one that speaks now.
pub(crate) async fn resolve_speech_model(app: &AppHandle, language: &str) -> Result<Resolved> {
    let preference = device_pref(app, &speech_model_pref_key(language)).await?;
    let installed = list_installed_tts_voices(app.clone()).await?;
    Ok(choice::resolve(
        language,
        preference.as_deref(),
        &installed,
        engine_enabled,
        engine_may_default,
    )?)
}
