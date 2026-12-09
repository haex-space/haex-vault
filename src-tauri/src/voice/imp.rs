//! Voice control with the `voice` feature: the recording state and the commands that start, stop
//! and cancel a recording and transcribe it with the chosen local model.

use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::watch;
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;

use crate::audio::stream::StreamSlot;
use crate::error::{HaexError, Result};
use crate::stt::interrupt::{match_interrupt, InterruptCommand};
use crate::vault_gate::VaultGate;

mod stt_model;

use stt_model::resolve_local_adapter;
pub(crate) use stt_model::resolve_stt_catalog_entry;
#[cfg(test)]
pub(crate) use stt_model::resolve_stt_catalog_entry_from_pref;

/// How often the cap-watcher polls `Capture::has_capped()` after
/// `start_voice_recording`. Coarse on purpose — FR-017 only needs the
/// cap to fire "soon after" 60s, not to the millisecond.
const CAP_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionResultWire {
    pub text: String,
    pub interrupt: Option<InterruptCommand>,
}

type StopOutcome = std::result::Result<TranscriptionResultWire, String>;

enum VoiceSlot {
    Idle,
    Recording(crate::audio::Capture),
    Transcribing(watch::Receiver<Option<StopOutcome>>),
}

/// Per-process voice pipeline state — at most one active recording or
/// pending transcription at a time (contracts/tauri-commands.md
/// `start_voice_recording`).
pub struct VoiceState {
    slot: Mutex<VoiceSlot>,
    /// The selected local model (Parakeet, spec 066 T134),
    /// loaded once on first use and kept warm — reloading it (a
    /// multi-second operation) per transcription would blow SC-001's
    /// 5-second budget. Push-to-talk and the voice assistant share it.
    adapter: AsyncMutex<Option<Arc<dyn crate::stt::SttAdapter>>>,
    /// The assistant's continuous audio stream while it runs (spec 066 T020).
    stream: StreamSlot,
    /// The speech model last spoken with and its catalog id (spec 066 T028, spec 081), kept
    /// warm like the STT adapter: loading Pocket takes about a second, Qwen3-TTS several.
    speech: AsyncMutex<Option<(String, Arc<dyn crate::tts::local::Engine>)>>,
    /// The language's Pocket model kept beside Qwen3-TTS as its reserve (spec 081 FR-010a).
    reserve: AsyncMutex<Option<(String, Arc<dyn crate::tts::local::Engine>)>>,
    /// Stops the voice sample that is playing, if any.
    preview: Mutex<Option<CancellationToken>>,
}

impl VoiceState {
    pub fn new() -> Self {
        Self {
            slot: Mutex::new(VoiceSlot::Idle),
            adapter: AsyncMutex::new(None),
            stream: StreamSlot::default(),
            speech: AsyncMutex::new(None),
            reserve: AsyncMutex::new(None),
            preview: Mutex::new(None),
        }
    }

    /// The speech model of `entry` in `dir`, loaded on first use and kept until another model
    /// is asked for or the vault closes. Pocket TTS or Qwen3-TTS, as the entry's engine says.
    pub(crate) async fn speech_model(
        &self,
        entry: &'static crate::tts::catalog::TtsCatalogEntry,
        dir: std::path::PathBuf,
        gate: &VaultGate,
    ) -> Result<Arc<dyn crate::tts::local::Engine>> {
        Self::load_into(&self.speech, entry, dir, gate).await
    }

    /// The reserve model of `entry` (a Pocket model) in `dir`, kept like the speech model in a
    /// slot of its own, so it never pushes the speech model out (spec 081 FR-010a).
    pub(crate) async fn reserve_model(
        &self,
        entry: &'static crate::tts::catalog::TtsCatalogEntry,
        dir: std::path::PathBuf,
        gate: &VaultGate,
    ) -> Result<Arc<dyn crate::tts::local::Engine>> {
        Self::load_into(&self.reserve, entry, dir, gate).await
    }

    async fn load_into(
        slot: &AsyncMutex<Option<(String, Arc<dyn crate::tts::local::Engine>)>>,
        entry: &'static crate::tts::catalog::TtsCatalogEntry,
        dir: std::path::PathBuf,
        gate: &VaultGate,
    ) -> Result<Arc<dyn crate::tts::local::Engine>> {
        let mut slot = slot.lock().await;
        if let Some((loaded, model)) = &*slot {
            if *loaded == entry.id {
                return Ok(Arc::clone(model));
            }
        }
        // Free the old model before the new one takes its memory.
        *slot = None;
        let model = gate
            .spawn_blocking(move || load_speech_model(entry, &dir))?
            .await
            .map_err(|e| HaexError::SpeechFailed {
                reason: format!("load the speech model: {e}"),
            })??;
        *slot = Some((entry.id.clone(), Arc::clone(&model)));
        Ok(model)
    }

    /// Drops the speech model `id` from both slots, so its files can be deleted (spec 081,
    /// operator 2026-11-06). A conversation that still holds it keeps its own handle until it
    /// ends.
    pub(crate) async fn forget_speech_model(&self, id: &str) {
        for slot in [&self.speech, &self.reserve] {
            let mut slot = slot.lock().await;
            if slot.as_ref().is_some_and(|(loaded, _)| loaded == id) {
                *slot = None;
            }
        }
    }

    /// Stops the voice sample that is playing and returns the token of the next one, a child
    /// of `closing` so a vault close stops it too.
    pub(crate) fn begin_preview(&self, closing: &CancellationToken) -> CancellationToken {
        let token = closing.child_token();
        let previous = self
            .preview
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(token.clone());
        if let Some(previous) = previous {
            previous.cancel();
        }
        token
    }

    /// Stops the voice sample or reading aloud that is playing, if any.
    pub(crate) fn stop_preview(&self) {
        if let Some(previous) = self
            .preview
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            previous.cancel();
        }
    }

    /// Clears the cached STT adapter so the next
    /// `resolve_local_adapter` call reloads instead of reusing a stale
    /// instance (spec 010's `invalidate_stt_model_cache`); switching the
    /// model drops the old one.
    pub(crate) async fn invalidate_stt_cache(&self) {
        *self.adapter.lock().await = None;
    }

    /// Stops a recording that is still running, if any. Idempotent.
    fn cancel_recording(&self) {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if let VoiceSlot::Recording(_) = &*slot {
            let VoiceSlot::Recording(capture) = std::mem::replace(&mut *slot, VoiceSlot::Idle)
            else {
                unreachable!()
            };
            capture.cancel();
        }
    }

    /// For the close (spec 013): releases the microphone and frees the cached Parakeet model
    /// while the process finishes ending.
    pub(crate) async fn reset_for_close(&self) {
        self.cancel_recording();
        self.stream.stop();
        self.invalidate_stt_cache().await;
        *self.speech.lock().await = None;
        *self.reserve.lock().await = None;
    }

    /// Cancels an active capture synchronously during close phase 1, so no microphone stream
    /// can survive while the gate drains the remaining tracked work.
    pub(crate) fn cancel_for_close(&self) {
        self.cancel_recording();
        self.stream.stop();
    }

    /// The audio stream push-to-talk and the assistant share.
    pub fn audio_stream(&self) -> &StreamSlot {
        &self.stream
    }

    /// The selected speech recognition model (Parakeet), loaded on first use and
    /// kept warm; push-to-talk and the voice assistant share this one instance (spec 066
    /// T043), so there is never a second model in memory.
    pub(crate) async fn stt_adapter(
        &self,
        app: &AppHandle,
    ) -> std::result::Result<Arc<dyn crate::stt::SttAdapter>, crate::stt::SttError> {
        resolve_local_adapter(app, self).await
    }
}

/// Loads the speech model of `entry` from `dir` with the engine the entry names (spec 081).
fn load_speech_model(
    entry: &'static crate::tts::catalog::TtsCatalogEntry,
    dir: &std::path::Path,
) -> std::result::Result<Arc<dyn crate::tts::local::Engine>, crate::tts::TtsError> {
    use crate::tts::catalog::TtsEngine;
    match entry.engine {
        TtsEngine::Pocket => Ok(Arc::new(crate::tts::local::PocketModel::load(dir, entry)?)),
        #[cfg(feature = "voice-qwen")]
        TtsEngine::Qwen3Tts => Ok(Arc::new(crate::tts::qwen::QwenModel::load(
            dir,
            entry,
            crate::tts::qwen::Placement::Cpu,
        )?)),
        #[cfg(not(feature = "voice-qwen"))]
        TtsEngine::Qwen3Tts => Err(crate::tts::TtsError::Unavailable {
            reason: "this build has no Qwen3-TTS".to_owned(),
        }),
    }
}

impl Default for VoiceState {
    fn default() -> Self {
        Self::new()
    }
}

/// Asks for the microphone before a recording (spec 043 FR-029): on Android the system asks
/// the person the first time and answers from then on; elsewhere it is always granted here.
pub(crate) async fn ensure_microphone(app: &AppHandle) -> Result<()> {
    use tauri_plugin_haex_android::{HaexAndroidExt, Permission, PermissionState};
    let app = app.clone();
    // The request blocks until the person answers the system's question.
    let state = tauri::async_runtime::spawn_blocking(move || {
        app.haex_android()
            .request_permission(Permission::Microphone)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|state| state)
    .map_err(|reason| {
        log::warn!("microphone permission: {reason}");
        HaexError::DeviceUnavailable
    })?;
    match state {
        PermissionState::Granted => Ok(()),
        _ => Err(HaexError::MicrophoneDenied),
    }
}

#[tauri::command]
pub async fn start_voice_recording(app: AppHandle, voice: State<'_, VoiceState>) -> Result<()> {
    ensure_microphone(&app).await?;
    let app_for_watcher = app.clone();
    app.state::<VaultGate>()
        .run(async move {
            let mut slot = voice.slot.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(&*slot, VoiceSlot::Idle) {
                return Err(HaexError::AlreadyRecording);
            }
            // While the assistant holds the microphone, record from its stream.
            let capture = match voice.stream.current() {
                Some(stream) => crate::audio::Capture::from_stream(&stream),
                None => crate::audio::Capture::start().map_err(|e| match e {
                    crate::audio::AudioError::DeviceUnavailable => HaexError::DeviceUnavailable,
                    // cpal does not surface a distinct OS-permission-denied error
                    // uniformly across desktop backends; Android asks before this
                    // (`ensure_microphone`).
                    crate::audio::AudioError::ConfigUnavailable { .. }
                    | crate::audio::AudioError::StartFailed { .. } => HaexError::DeviceUnavailable,
                })?,
            };
            *slot = VoiceSlot::Recording(capture);
            drop(slot);
            spawn_cap_watcher(app_for_watcher);
            Ok(())
        })
        .await?
}

#[tauri::command]
pub async fn stop_voice_recording(
    app: AppHandle,
    voice: State<'_, VoiceState>,
) -> Result<TranscriptionResultWire> {
    app.state::<VaultGate>().run(do_stop(&app, &voice)).await?
}

/// Spec 010: clears the warm-cached Parakeet adapter so the next
/// `resolve_local_adapter` call picks up a change to the
/// `voice.stt_model_id` preference instead of continuing to serve the
/// previously-loaded tier for the rest of the process lifetime.
/// Registered in every feature combination (mirrors
/// `start_voice_recording`'s registration discipline) so the frontend
/// can call it unconditionally after a Settings switch; a build
/// without `voice` has no cache to clear and is a successful no-op.
#[tauri::command]
pub async fn invalidate_stt_model_cache(voice: State<'_, VoiceState>) -> Result<()> {
    voice.invalidate_stt_cache().await;
    Ok(())
}

#[tauri::command]
pub async fn cancel_voice_recording(voice: State<'_, VoiceState>) -> Result<()> {
    // Idempotent: cancelling while idle or already transcribing is not
    // an error (contracts/tauri-commands.md).
    voice.cancel_recording();
    Ok(())
}

/// Shared by the manual `stop_voice_recording` command and the
/// max-duration cap watcher. The first caller to find `Recording` owns
/// the transition to `Transcribing` and spawns the actual work;
/// anyone else (including a concurrent caller here) observes
/// `Transcribing` and awaits the same coalesced result instead of
/// starting a second transcription or returning `NotRecording`
/// (data-model.md "Backend-seitig wird der Puffer... atomar...").
async fn do_stop(app: &AppHandle, voice: &VoiceState) -> Result<TranscriptionResultWire> {
    let mut rx = {
        let mut slot = voice.slot.lock().unwrap_or_else(|e| e.into_inner());
        match std::mem::replace(&mut *slot, VoiceSlot::Idle) {
            VoiceSlot::Idle => return Err(HaexError::NotRecording),
            VoiceSlot::Recording(capture) => {
                let pcm = capture.stop();
                let (tx, rx) = watch::channel(None);
                *slot = VoiceSlot::Transcribing(rx.clone());
                let app_task = app.clone();
                app.state::<VaultGate>().spawn(async move {
                    let voice_task = app_task.state::<VoiceState>();
                    let result = run_transcription(&app_task, &voice_task, pcm).await;
                    let _ = tx.send(Some(result));
                    *voice_task.slot.lock().unwrap_or_else(|e| e.into_inner()) = VoiceSlot::Idle;
                })?;
                rx
            }
            VoiceSlot::Transcribing(rx) => {
                *slot = VoiceSlot::Transcribing(rx.clone());
                rx
            }
        }
    };
    loop {
        if let Some(result) = rx.borrow().clone() {
            return result.map_err(|reason| HaexError::TranscriptionFailed { reason });
        }
        if rx.changed().await.is_err() {
            return Err(HaexError::TranscriptionFailed {
                reason: "voice pipeline closed unexpectedly".into(),
            });
        }
    }
}

/// Polls the max-duration cap (FR-017), runs the same coalesced stop path
/// a manual `stop_voice_recording` call would, and emits the completed
/// result as the event payload. Emitting the result after `do_stop`
/// completes lets the renderer consume it without issuing a second stop
/// request after the slot has returned to `Idle`.
fn spawn_cap_watcher(app: AppHandle) {
    // A closing gate refuses the watcher, and there is nothing left to cap then.
    let gate = app.state::<VaultGate>().inner().clone();
    let _ = gate.spawn(async move {
        loop {
            tokio::time::sleep(CAP_POLL_INTERVAL).await;
            let voice = app.state::<VoiceState>();
            let capped = {
                let slot = voice.slot.lock().unwrap_or_else(|e| e.into_inner());
                match &*slot {
                    VoiceSlot::Recording(capture) => {
                        if capture.has_capped() {
                            true
                        } else {
                            continue;
                        }
                    }
                    _ => return,
                }
            };
            if capped {
                let outcome = do_stop(&app, &voice).await;
                let payload = capped_event_payload(outcome);
                let _ = app.emit("voice-recording-capped", payload);
                return;
            }
        }
    });
}

/// Converts the completed cap-watcher outcome into the optional event
/// payload consumed by the renderer. Failed transcriptions use `None` so
/// the renderer can enter its generic error state without retrying stop.
pub(crate) fn capped_event_payload(
    outcome: crate::error::Result<TranscriptionResultWire>,
) -> Option<TranscriptionResultWire> {
    outcome.ok()
}

/// Resolves the active transcription adapter and runs it. US3 (external
/// provider selection) is not implemented — always the bundled local
/// adapter for now.
async fn run_transcription(
    app: &AppHandle,
    voice: &VoiceState,
    pcm: crate::stt::CanonicalPcm,
) -> StopOutcome {
    let adapter = resolve_local_adapter(app, voice)
        .await
        .map_err(|e| e.to_string())?;
    let text = adapter.transcribe(&pcm).await.map_err(|e| e.to_string())?;
    let interrupt = match_interrupt(&text);
    Ok(TranscriptionResultWire { text, interrupt })
}

#[cfg(test)]
#[path = "imp_test_support.rs"]
mod test_support;
