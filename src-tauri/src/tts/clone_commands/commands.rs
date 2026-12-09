//! The Tauri commands that record, read, preview, save and delete an own voice.

use super::super::commands::VoiceOption;
use super::super::voices::VoiceRef;
use super::super::LANGUAGES;
#[cfg(feature = "voice")]
use super::imp;
#[cfg(not(feature = "voice"))]
use super::no_voice;
#[cfg(feature = "voice")]
use super::MAX_FILE_BYTES;
use super::{checked_save, invalid, CloneCheck, CloneSession};
use crate::error::Result;
use crate::files::picked::PickedFile;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::tts_voices;
use tauri::{AppHandle, State};
use uuid::Uuid;

/// Starts recording a voice from the microphone; the level arrives as [`EVENT_CLONE_LEVEL`].
#[tauri::command]
pub async fn tts_clone_record_start(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<CloneSession> {
    #[cfg(feature = "voice")]
    {
        let session_id = state
            .gate()
            .run(async { imp::record_start(&app, &state).await })
            .await??;
        Ok(CloneSession { session_id })
    }
    #[cfg(not(feature = "voice"))]
    {
        let _ = (app, state);
        Err(no_voice())
    }
}

/// Ends the recording of `session_id` and checks it.
#[tauri::command]
pub async fn tts_clone_record_stop(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: Uuid,
) -> Result<CloneCheck> {
    #[cfg(feature = "voice")]
    {
        state
            .gate()
            .run(async { imp::record_stop(&app, &state, session_id).await })
            .await?
    }
    #[cfg(not(feature = "voice"))]
    {
        let _ = (app, state, session_id);
        Err(no_voice())
    }
}

/// Cancels a recording session without keeping its audio (`SpeakerEnrolDialog` on close or start over).
#[tauri::command]
pub async fn tts_clone_record_cancel(app: AppHandle, session_id: Uuid) -> Result<()> {
    #[cfg(feature = "voice")]
    {
        imp::end(&app, session_id);
        Ok(())
    }
    #[cfg(not(feature = "voice"))]
    {
        let _ = (app, session_id);
        Err(no_voice())
    }
}

/// Reads a voice from the chosen audio file (MP3, WAV, OGG, FLAC, M4A; its first 30 seconds) and
/// checks it. Takes the picked file like the import of an own tone, so it works with Android's
/// content URIs too (the contract's `{path}`).
#[tauri::command]
pub async fn tts_clone_from_file(
    app: AppHandle,
    state: State<'_, AppState>,
    file: PickedFile,
) -> Result<CloneCheck> {
    #[cfg(feature = "voice")]
    {
        use crate::files::picked;
        let name = picked::display_name(&app, &file);
        let bytes = picked::read(&app, &file, MAX_FILE_BYTES)?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(invalid("tooLarge"));
        }
        let extension = name
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase());
        state
            .gate()
            .run(async { imp::from_file(&app, &state, bytes, extension).await })
            .await?
    }
    #[cfg(not(feature = "voice"))]
    {
        let _ = (app, state, file);
        Err(no_voice())
    }
}

/// Speaks a sample in `language` with the checked recording of `session_id`, at `rate` (default
/// 1.0), downloading the speech model of the language first.
#[tauri::command]
pub async fn tts_clone_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: Uuid,
    language: String,
    rate: Option<f32>,
) -> Result<()> {
    if !LANGUAGES.contains(&language.as_str()) {
        return Err(invalid("unknownLanguage"));
    }
    let rate = super::super::checked_rate(rate.unwrap_or(super::super::RATE_DEFAULT))?;
    #[cfg(feature = "voice")]
    {
        let (wav, _, _) = imp::recording_of(&app, session_id)?;
        let voice = super::super::voices::Chosen::Own {
            id: session_id.to_string(),
            language,
            wav,
        };
        state
            .gate()
            .run(super::super::preview::run(&app, &state, voice, rate))
            .await?
    }
    #[cfg(not(feature = "voice"))]
    {
        let _ = (app, state, session_id, rate);
        Err(no_voice())
    }
}

/// Keeps the checked recording of `session_id` as an own voice of the vault. Refused without
/// `consent` (FR-050) or when the check found a problem.
#[tauri::command]
pub async fn tts_clone_save(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: Uuid,
    name: String,
    language: String,
    consent: bool,
) -> Result<VoiceOption> {
    let name = checked_save(&name, &language, consent).map_err(invalid)?;
    #[cfg(feature = "voice")]
    {
        let (wav, sample_rate, ok) = imp::recording_of(&app, session_id)?;
        if !ok {
            return Err(invalid("checkFailed"));
        }
        let now = crate::passwords::clock::unix_millis(std::time::SystemTime::now());
        let db = active_database(&state)?;
        let stored = db
            .write(move |tx| {
                tts_voices::insert(
                    tx,
                    tts_voices::NewVoice {
                        name: &name,
                        language: &language,
                        wav: &wav,
                        sample_rate,
                        consent_confirmed_at: now,
                    },
                    now,
                )
            })
            .await?;
        imp::end(&app, session_id);
        let hw = crate::hardware::probe_async().await;
        let installed = super::super::commands::list_installed_tts_voices(app.clone()).await?;
        super::super::commands::voice_options_on_device(&app, &[], &[stored], &installed, &hw)
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| invalid("unknownLanguage"))
    }
    #[cfg(not(feature = "voice"))]
    {
        let _ = (app, state, session_id, name);
        Err(no_voice())
    }
}

/// Deletes an own voice on every device (FR-050); devices that spoke with it fall back to the
/// default of its language. Deleting a voice that is already gone is not an error.
#[tauri::command]
pub async fn tts_voice_delete(state: State<'_, AppState>, voice: String) -> Result<()> {
    match VoiceRef::parse(&voice) {
        Some(VoiceRef::Clone(id)) => {
            let id = Uuid::parse_str(&id).map_err(|_| invalid("unknownVoice"))?;
            let db = active_database(&state)?;
            db.write(move |tx| tts_voices::delete(tx, id)).await?;
            Ok(())
        }
        Some(VoiceRef::Builtin(_)) => Err(invalid("builtinVoice")),
        Some(VoiceRef::Model { .. }) => Err(super::super::TtsError::Unavailable {
            reason: "imported models arrive with PR K part 2".to_owned(),
        }
        .into()),
        None => Err(invalid("unknownVoice")),
    }
}
