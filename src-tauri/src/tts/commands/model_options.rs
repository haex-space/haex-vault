//! The speech models the settings page offers for a language (spec 081).

use super::super::catalog::{self, TtsCatalogEntry, TtsEngine};
use super::super::choice::Resolved;
use super::super::files;
use super::super::TtsError;
use super::{engine_enabled, list_installed_tts_voices, resolve_speech_model};
use crate::error::{HaexError, Result};
use crate::hardware;
use serde::Serialize;
use tauri::AppHandle;

/// One speech model the settings page offers for a language (spec 081
/// contracts/tauri-commands.md).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechModelOption {
    pub id: String,
    pub name: String,
    pub engine: TtsEngine,
    pub languages: Vec<String>,
    pub license: String,
    pub size_bytes: u64,
    pub installed: bool,
    pub fit: hardware::Fit,
    pub speed: super::super::speed::Speed,
    pub ratio: Option<f64>,
    pub acceleration: &'static str,
    pub chosen: bool,
    pub is_default: bool,
}

/// The speech models that speak `language` in this build, best-sounding first, with what is
/// installed, how each fits and how fast each spoke here (`run_of`: the measurement of an entry on
/// its acceleration).
pub fn speech_model_options(
    language: &str,
    resolved: &Resolved,
    installed: &[String],
    hw: &hardware::HardwareInfo,
    run_of: impl Fn(&TtsCatalogEntry) -> super::super::speed::Run,
) -> std::result::Result<Vec<SpeechModelOption>, TtsError> {
    Ok(catalog::for_language(language)?
        .into_iter()
        .filter(|entry| engine_enabled(entry.engine))
        .map(|entry| {
            let run = run_of(entry);
            SpeechModelOption {
                id: entry.id.clone(),
                name: entry.name.clone(),
                engine: entry.engine,
                languages: entry.languages.clone(),
                license: entry.license.clone(),
                size_bytes: entry.approx_size_bytes,
                installed: installed.contains(&entry.id),
                fit: catalog::fit(entry, hw),
                speed: run.speed(),
                ratio: run.ratio(),
                // Both engines run on the processor until the graphics card ledger (T044).
                acceleration: "cpu",
                chosen: resolved.chosen.is_some_and(|c| c.id == entry.id),
                is_default: resolved.default.id == entry.id,
            }
        })
        .collect())
}

/// The speech models of `language` for the settings page (spec 081 T010, T036).
#[tauri::command]
pub async fn tts_speech_models(app: AppHandle, language: String) -> Result<Vec<SpeechModelOption>> {
    let hw = hardware::probe_async().await;
    let resolved = resolve_speech_model(&app, &language).await?;
    let installed = list_installed_tts_voices(app.clone()).await?;
    let app_for_dirs = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        speech_model_options(&language, &resolved, &installed, &hw, |entry| {
            files::resolve_model_dir(&app_for_dirs, entry)
                .map(|dir| super::super::speed::of_model(&dir, "cpu"))
                .unwrap_or_default()
        })
    })
    .await
    .map_err(|e| HaexError::CrdtInit {
        reason: format!("list speech models: {e}"),
    })?
    .map_err(Into::into)
}
