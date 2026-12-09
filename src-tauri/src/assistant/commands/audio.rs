//! What a conversation speaks and listens with: the device settings, the loaded models and the opened microphone and speaker.

use super::super::assets;
use super::super::conversation::{Timing, PREF_CONTINUE_MINS};
use super::super::passage::PassageLanguage;
use super::{
    make_fallback_notice, Msg, RealPorts, PAUSE_MS_DEFAULT, PREF_PAUSE_MS, PREF_TONES_ENABLED,
    PREF_TONES_VOLUME, TONES_VOLUME_DEFAULT,
};
use crate::audio::stream::AudioStream;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::storage::preferences::{self, PrefScope};
use crate::tts::commands::PREF_SPEECH_RATE;
use crate::tts::local::{Engine, LanguageVoices, Reference, Speaker, SpeechOut};
use crate::tts::{self, voices};
use crate::vault_gate::VaultGate;
use crate::voice::VoiceState;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

/// What a conversation speaks and listens with.
pub(super) struct Audio {
    pub(super) stream: Arc<AudioStream>,
    pub(super) speaker: Speaker,
    /// The language of each sentence of the answer being spoken (FR-022d).
    pub(super) passage: PassageLanguage,
    /// The voices of other languages for passages, loaded when first needed (FR-022d).
    pub(super) other_voices: Arc<dyn LanguageVoices>,
    /// The live enrolled-speaker policy (FR-016a), including changes from other devices.
    pub(super) speakers: Arc<super::super::speakers::LiveGate>,
    pub(super) speaker_changes_cancel: CancellationToken,
    pub(super) engine: Arc<dyn Engine>,
    /// The language's Pocket model while the engine speaks in parts (spec 081 FR-010a).
    pub(super) reserve: Option<Arc<dyn Engine>>,
    /// Checks that a generated part is speech (spec 081 FR-010a).
    pub(super) speech: Option<Arc<dyn tts::check::SpeechShare>>,
    /// Measures how fast the engine speaks; each answer is stored once it is over (spec 081
    /// FR-007).
    pub(super) meters: Vec<(
        Arc<tts::speed::Meter>,
        &'static tts::catalog::TtsCatalogEntry,
    )>,
    pub(super) model: &'static tts::catalog::TtsCatalogEntry,
    /// Shares the once-per-conversation fallback notification guard.
    pub(super) fallback_sent: Arc<AtomicBool>,
    pub(super) reference: Arc<Reference>,
    pub(super) rate: f32,
    pub(super) tones_enabled: bool,
    pub(super) vad_model: PathBuf,
    pub(super) pause_ms: u32,
    /// The wake word models (FR-011); `None` only when they did not load, then a conversation
    /// starts as soon as the assistant is switched on.
    pub(super) wake: Option<Arc<super::super::wakeword::model::Models>>,
    pub(super) wake_rule: super::super::wakeword::Rule,
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.speaker_changes_cancel.cancel();
    }
}

pub(super) fn follow_speaker_gate(
    app: AppHandle,
    mut changes: tokio::sync::broadcast::Receiver<Arc<Vec<String>>>,
    speakers: Arc<super::super::speakers::LiveGate>,
    stop: CancellationToken,
) {
    let gate = app.state::<AppState>().gate().clone();
    if let Err(error) = gate.spawn(async move {
        loop {
            let refresh = tokio::select! {
                () = stop.cancelled() => return,
                event = changes.recv() => match event {
                    Ok(tables) => tables.iter().any(|table| {
                        table == "haex_assistant_speakers" || table == "preferences"
                    }),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => true,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                },
            };
            if refresh {
                speakers.replace(super::super::speakers::gate(&app).await);
            }
        }
    }) {
        log::warn!("assistant: speaker gate changes will not be followed: {error}");
    }
}

/// The device settings the assistant reads when a conversation starts.
pub(super) struct Settings {
    pub(super) timing: Timing,
    pub(super) pause_ms: u32,
    pub(super) rate: f32,
    pub(super) voice: Option<String>,
    pub(super) tones_enabled: bool,
    pub(super) tones_volume: u8,
    pub(super) sensitivity: super::super::wakeword::Sensitivity,
}

pub(super) async fn read_settings(app: &AppHandle, language: &str) -> Result<Settings> {
    let state = app.state::<AppState>();
    let db = crate::state_utils::active_database(&state)?;
    let device = crate::device::commands::resolve_vault_device_uuid(app, &db).await?;
    let voice_key = tts::commands::voice_pref_key(language);
    let keys = [
        PREF_CONTINUE_MINS.to_owned(),
        PREF_PAUSE_MS.to_owned(),
        PREF_SPEECH_RATE.to_owned(),
        voice_key,
        PREF_TONES_ENABLED.to_owned(),
        PREF_TONES_VOLUME.to_owned(),
        super::super::wakeword::PREF_SENSITIVITY.to_owned(),
    ];
    let values = db
        .read(move |r| {
            keys.iter()
                .map(|key| preferences::get(r, PrefScope::Device(device), key))
                .collect::<std::result::Result<Vec<_>, _>>()
        })
        .await?;
    let int = |i: usize| {
        values[i]
            .as_deref()
            .and_then(|v| v.trim().parse::<i64>().ok())
    };
    Ok(Settings {
        timing: Timing::from_prefs(int(0)),
        pause_ms: int(1).map_or(PAUSE_MS_DEFAULT, |v| v.clamp(0, i64::from(u32::MAX)) as u32),
        rate: values[2]
            .as_deref()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .and_then(|v| tts::checked_rate(v).ok())
            .unwrap_or(tts::RATE_DEFAULT),
        voice: values[3].clone(),
        tones_enabled: values[4]
            .as_deref()
            .is_none_or(|v| !matches!(v.trim(), "false" | "0")),
        tones_volume: int(5).map_or(TONES_VOLUME_DEFAULT, |v| v.clamp(0, 100) as u8),
        sensitivity: super::super::wakeword::Sensitivity::parse(values[6].as_deref()),
    })
}

/// Loads what a conversation needs and opens microphone and speaker. Nothing is downloaded here:
/// a missing model is reported, the settings page offers the download (FR-005).
pub(super) async fn open_audio(ports: &mut RealPorts, language: &str) -> Result<(Audio, Timing)> {
    let app = ports.app.clone();
    let settings = read_settings(&app, language).await?;
    let vad_model = assets::vad_model_path(&app)?;
    let wake = load_wake_word(&app, &ports.gate).await;
    let voice_state = app.state::<VoiceState>();
    // Warm the speech recognition model now, not at the first utterance.
    voice_state.stt_adapter(&app).await?;

    // The chosen speech model when it is installed, else the one that speaks without a choice
    // (spec 081 FR-012, FR-014).
    // Qwen3-TTS speaks in parts: its reserve and the check for parts without speech (spec 081
    // FR-010a).
    let (resolved, engines) = tts::commands::load_installed(&app, &ports.gate, language).await?;
    let entry = resolved.speaking;
    let fallback_sent = Arc::new(AtomicBool::new(false));
    // Pocket speaks instead of the model the user chose: say why, once per conversation (spec
    // 081 contracts/tauri-commands.md).
    let fallback_notice = resolved
        .chosen
        .map(|chosen| make_fallback_notice(&app, chosen, &fallback_sent));
    if let (Some(chosen), Some(notify)) = (resolved.chosen, fallback_notice.as_ref()) {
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
    let (engine, reserve) = (engines.engine, engines.reserve);
    // Pocket and Qwen3-TTS run on the processor until the graphics card ledger (spec 081 T044).
    let meter = Arc::new(tts::speed::Meter::new(&engines.dir, "cpu"));
    let model = engines.entry;
    let speech = engine
        .part_words()
        .map(|_| Arc::new(tts::check::Level) as Arc<dyn tts::check::SpeechShare>);
    // An own voice (spec 066 FR-049) speaks while it is in the vault; otherwise the built-in
    // default of the language.
    let own =
        tts::commands::own_recording(&app.state::<AppState>(), settings.voice.as_deref()).await?;
    let voice = voices::choose(settings.voice.as_deref(), language, own)?;
    let reference = Arc::new(voice.reference()?);

    // Subscribe before loading the initial policy so a concurrent local or synced change cannot be
    // missed between the read and the start of the watcher.
    let state = app.state::<AppState>();
    let changes = state.vault_changes().subscribe();
    let initial_speakers = super::super::speakers::gate(&app).await?;
    let speakers = Arc::new(super::super::speakers::LiveGate::new(initial_speakers));
    let speaker_changes_cancel = CancellationToken::new();

    crate::voice::ensure_microphone(&app).await?;
    let gate = ports.gate.clone();
    let stream = ports
        .gate
        .spawn_blocking(move || AudioStream::open_devices(&gate))?
        .await
        .map_err(|e| HaexError::SpeechFailed {
            reason: format!("open the audio devices: {e}"),
        })?
        .map_err(|e| {
            log::warn!("assistant: open the audio devices: {e}");
            HaexError::DeviceUnavailable
        })?;
    let stream = Arc::new(stream);
    stream.mixer().set_tone_volume(settings.tones_volume);
    ports.session += 1;
    let session = ports.session;
    let inbox = ports.inbox.clone();
    let speaker = Speaker::start_reporting(
        &ports.gate,
        Arc::clone(&stream) as Arc<dyn SpeechOut>,
        Arc::new(move |ticket| {
            let _ = inbox.send(Msg::Played { session, ticket });
        }),
    )?;
    voice_state
        .audio_stream()
        .replace(Some(Arc::clone(&stream)));
    follow_speaker_gate(
        app.clone(),
        changes,
        Arc::clone(&speakers),
        speaker_changes_cancel.clone(),
    );
    Ok((
        Audio {
            stream,
            speaker,
            passage: PassageLanguage::new(language),
            other_voices: tts::languages::AppVoices::new(app.clone()),
            speakers,
            speaker_changes_cancel,
            engine,
            reserve,
            speech,
            meters: vec![(meter, model)],
            model,
            reference,
            rate: settings.rate,
            tones_enabled: settings.tones_enabled,
            fallback_sent,
            vad_model,
            pause_ms: settings.pause_ms,
            wake,
            wake_rule: settings.sensitivity.rule(),
        },
        settings.timing,
    ))
}

/// The wake word models: the newest version on this device that loads, else the bundled one
/// (`wakeword::update`); models that do not load at all are reported and the assistant works as
/// without them. Also looks for a newer version
/// once per run, which is used the next time the assistant is switched on.
pub(super) async fn load_wake_word(
    app: &AppHandle,
    gate: &VaultGate,
) -> Option<Arc<super::super::wakeword::model::Models>> {
    use super::super::wakeword::update;
    let root = update::root(app).ok();
    let loaded = gate
        .spawn_blocking(move || update::load(root.as_deref()))
        .ok()?
        .await;
    tauri::async_runtime::spawn(update::check(app.clone()));
    match loaded {
        Ok(Ok(models)) => Some(models),
        Ok(Err(error)) => {
            log::warn!("assistant: the wake word models did not load: {error}");
            None
        }
        Err(error) => {
            log::warn!("assistant: loading the wake word models stopped: {error}");
            None
        }
    }
}
