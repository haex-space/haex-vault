//! The commands of the voice assistant (spec 066 T044, contracts/tauri-commands.md) and the
//! runtime that drives [`Core`] with the real audio stream, speaker, listener and chat turns.
//!
//! One task per process owns the `Core` and takes everything in order through one inbox: the
//! commands, the utterances of the listener, the outputs of the round and the speaker's reports.
//! It ends with the vault (`VaultGate`), which releases microphone and speaker.
//!
//! The assistant is switched on and off by one toggle (`assistant_set_enabled`, operator
//! 2026-11-02): on prepares the models and opens the microphone, off closes it. haex then waits for
//! "Haex" / "Hey Haex" (the bundled wake word models); only if they do not load, on starts a
//! conversation at once and the assistant switches itself off after a pause.

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter, Listener, Manager, State};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::conversation::Timing;
use super::driver::{Core, Input, StateWire};
use super::listen::{self};
use super::vad::Utterance;
use crate::chat::events::{
    ChoiceResolvedEvent, ToolPermissionResolvedEvent, EVENT_CHOICE_RESOLVED,
    EVENT_TOOL_PERMISSION_RESOLVED,
};
use crate::error::Result;
use crate::local_time::Clock;
use crate::state::AppState;
use crate::storage::preferences::{self, PrefScope};
use crate::storage::voice_transcript::{self, NewEntry, Outcome, TranscriptEntry};
use crate::vault_gate::VaultGate;

mod audio;
mod ports;
mod runtime;
mod speech_io;

use audio::{open_audio, Audio};
use runtime::{closing, error_payload, make_fallback_notice, run};

/// Event with the state of the assistant (`AssistantStateWire`).
pub const EVENT_STATE: &str = "assistant-state";
/// Event when something keeps the assistant from working (`{kind, message}`).
pub const EVENT_ERROR: &str = "assistant-error";
/// Event with every transcript entry once it is stored (`TranscriptEntryWire`).
pub const EVENT_TRANSCRIPT: &str = "assistant-transcript";

/// The toggle and the mute of this device, kept across a restart and restored after unlock by the
/// window (FR-002, data-model.md): it knows the language and the clock a conversation needs.
pub const PREF_ENABLED: &str = "assistant.enabled";
pub const PREF_MUTED: &str = "assistant.muted";
const PREF_PAUSE_MS: &str = "assistant.pauseMs";
const PREF_TONES_ENABLED: &str = "assistant.tones.enabled";
const PREF_TONES_VOLUME: &str = "assistant.tones.volume";
/// Defaults of data-model.md.
const PAUSE_MS_DEFAULT: u32 = 1500;
const TONES_VOLUME_DEFAULT: u8 = 60;

/// The assistant of this process, as managed state.
#[derive(Default)]
pub struct AssistantDriver {
    inbox: Mutex<Option<mpsc::UnboundedSender<Msg>>>,
    state: Arc<Mutex<Option<StateWire>>>,
}

enum Msg {
    SetEnabled {
        enabled: bool,
        language: String,
        clock: Clock,
        reply: oneshot::Sender<Result<()>>,
    },
    RefreshSpeechModel {
        language: String,
        reply: oneshot::Sender<Result<()>>,
    },
    Input(Input),
    /// The speaker of audio session `session` finished a sentence.
    Played {
        session: u64,
        ticket: u64,
    },
    /// Listener `listener` cut an utterance; it still has to be transcribed.
    Utterance {
        listener: u64,
        utterance: Utterance,
    },
    /// Answers once everything sent before is handled.
    Flush(oneshot::Sender<()>),
}

impl AssistantDriver {
    pub fn state(&self) -> StateWire {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(StateWire::off)
    }

    /// The inbox of the running task, started on first use.
    fn inbox(&self, app: &AppHandle, gate: &VaultGate) -> Result<mpsc::UnboundedSender<Msg>> {
        let mut slot = self.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(inbox) = slot.as_ref().filter(|inbox| !inbox.is_closed()) {
            return Ok(inbox.clone());
        }
        let (inbox, messages) = mpsc::unbounded_channel();
        let (notes, to_write) = mpsc::unbounded_channel();
        gate.spawn(write_notes(app.clone(), to_write))?;
        let ports = RealPorts {
            app: app.clone(),
            gate: gate.clone(),
            inbox: inbox.clone(),
            notes,
            shared: Arc::clone(&self.state),
            session: 0,
            audio: None,
            listening: None,
            watching: None,
            wake_watching: None,
            turn: None,
            chat_round: Arc::new(AtomicU64::new(0)),
            language: "en".to_owned(),
            clock: Clock::at(0, 0),
        };
        let core = Core::new("en", Timing::default(), Instant::now());
        // An approval a window decides ends the spoken question, and a spoken one comes back here too.
        let decided = {
            let inbox = inbox.clone();
            app.listen(
                EVENT_TOOL_PERMISSION_RESOLVED,
                move |event| match serde_json::from_str::<ToolPermissionResolvedEvent>(
                    event.payload(),
                ) {
                    Ok(event) => {
                        let _ = inbox.send(Msg::Input(Input::ApprovalDecided {
                            id: event.request_id.to_string(),
                            allow: event.allowed,
                        }));
                    }
                    Err(error) => log::warn!("assistant: read a decided approval: {error}"),
                },
            )
        };
        // The same for the agent's questions (US4).
        let answered = {
            let inbox = inbox.clone();
            app.listen(
                EVENT_CHOICE_RESOLVED,
                move |event| match serde_json::from_str::<ChoiceResolvedEvent>(event.payload()) {
                    Ok(event) => {
                        let _ = inbox.send(Msg::Input(Input::ChoiceAnswered {
                            id: event.request_id.to_string(),
                            declined: event.declined,
                        }));
                    }
                    Err(error) => log::warn!("assistant: read an answered choice: {error}"),
                },
            )
        };
        let (task_app, token) = (app.clone(), gate.token());
        gate.spawn(async move {
            run(core, ports, messages, token).await;
            task_app.unlisten(decided);
            task_app.unlisten(answered);
        })?;
        *slot = Some(inbox.clone());
        Ok(inbox)
    }

    fn send(&self, app: &AppHandle, gate: &VaultGate, msg: Msg) -> Result<()> {
        self.inbox(app, gate)?.send(msg).map_err(|_| closing())
    }

    /// Sends `input` and waits until it is handled.
    async fn handle(&self, app: &AppHandle, gate: &VaultGate, input: Input) -> Result<()> {
        self.send(app, gate, Msg::Input(input))?;
        let (done, handled) = oneshot::channel();
        self.send(app, gate, Msg::Flush(done))?;
        handled.await.map_err(|_| closing())
    }
}

struct RunningTurn {
    round: u64,
    cancel: CancellationToken,
    abort_requested: Arc<std::sync::atomic::AtomicBool>,
    /// The chat turn of this round (the id of its assistant message), once it has started: a stop
    /// ends this turn only, never one a window runs beside it (spec 068 R1).
    chat_turn: Arc<Mutex<Option<Uuid>>>,
}

/// What [`write_notes`] stores.
enum NoteWrite {
    Append(NewEntry),
    /// The question `ref_id` ended with `outcome`.
    Settle {
        ref_id: String,
        outcome: Outcome,
    },
}

struct RealPorts {
    app: AppHandle,
    gate: VaultGate,
    inbox: mpsc::UnboundedSender<Msg>,
    /// Transcript entries for [`write_notes`], in order.
    notes: mpsc::UnboundedSender<NoteWrite>,
    shared: Arc<Mutex<Option<StateWire>>>,
    /// Counts audio sessions; reports of an earlier speaker are dropped.
    session: u64,
    audio: Option<Audio>,
    listening: Option<(u64, CancellationToken)>,
    /// The barge-in watcher while haex speaks (FR-016).
    watching: Option<listen::Watching>,
    /// The wake word watcher while haex is "bereit" (FR-011).
    wake_watching: Option<listen::WakeWatching>,
    turn: Option<RunningTurn>,
    /// The round whose chat turn has started, so an abort never hits a turn of a window.
    chat_round: Arc<AtomicU64>,
    language: String,
    clock: Clock,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// `at` as Unix milliseconds.
fn unix_ms(at: Instant) -> i64 {
    now_ms() - Instant::now().saturating_duration_since(at).as_millis() as i64
}

/// `TranscriptEntryWire` of contracts/tauri-commands.md: a stored entry; `final` is always true
/// for now, text that is still being spoken is not sent yet.
#[derive(Clone, serde::Serialize)]
struct TranscriptEntryWire {
    #[serde(flatten)]
    entry: TranscriptEntry,
    #[serde(rename = "final")]
    is_final: bool,
}

/// Stores transcript entries one after the other, so `seq` follows the order of the
/// conversation, and shows each to the window.
async fn write_notes(app: AppHandle, mut notes: mpsc::UnboundedReceiver<NoteWrite>) {
    while let Some(write) = notes.recv().await {
        let state = app.state::<AppState>();
        let entry = match write {
            NoteWrite::Append(entry) => entry,
            NoteWrite::Settle { ref_id, outcome } => {
                // The open transcript page reads the table again after a change.
                let settled = async {
                    crate::state_utils::active_database(&state)?
                        .write(move |tx| voice_transcript::set_outcome(tx, &ref_id, &outcome))
                        .await
                }
                .await;
                if let Err(error) = settled {
                    log::warn!("assistant: could not store how a question ended: {error}");
                }
                continue;
            }
        };
        let stored = async {
            let db = crate::state_utils::active_database(&state)?;
            let now = now_ms();
            db.write(move |tx| voice_transcript::append(tx, entry, now))
                .await
        }
        .await;
        match stored {
            Ok(entry) => {
                let _ = app.emit(
                    EVENT_TRANSCRIPT,
                    TranscriptEntryWire {
                        entry,
                        is_final: true,
                    },
                );
            }
            Err(error) => log::warn!("assistant: could not store a transcript entry: {error}"),
        }
    }
}

#[tauri::command]
pub async fn assistant_get_state(driver: State<'_, AssistantDriver>) -> Result<StateWire> {
    Ok(driver.state())
}

/// The toggle of the assistant (FR-001, operator 2026-11-02). On loads the models of the
/// conversation language (FR-002a: the one chosen on this device's assistant page, else the
/// vault's interface language; `language`, the window's, only when neither is known; nothing is
/// downloaded) and opens the microphone;
/// off ends a conversation, aborts a running round and closes the microphone.
/// `utc_offset_minutes` is the window's offset from UTC, for dates and times spoken in local time.
#[tauri::command]
pub async fn assistant_set_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    driver: State<'_, AssistantDriver>,
    enabled: bool,
    language: String,
    utc_offset_minutes: i32,
) -> Result<StateWire> {
    let gate = state.gate().clone();
    let language = if enabled {
        conversation_language(&app, &state, language).await?
    } else {
        language
    };
    let (reply, replied) = oneshot::channel();
    driver.send(
        &app,
        &gate,
        Msg::SetEnabled {
            enabled,
            language,
            clock: Clock::now(utc_offset_minutes),
            reply,
        },
    )?;
    gate.run(replied).await?.map_err(|_| closing())??;
    // Switched off, the driver forgets the mute too.
    remember(&app, &state, PREF_ENABLED, enabled).await;
    if !enabled {
        remember(&app, &state, PREF_MUTED, false).await;
    }
    Ok(driver.state())
}

/// The language of a spoken conversation on this device (FR-002a): its choice on the assistant
/// page, else the interface language. A failed read falls back to the window's `language` like a
/// typed turn does (`chat::send`), so it never keeps the assistant from starting.
pub(super) async fn conversation_language(
    app: &AppHandle,
    state: &State<'_, AppState>,
    language: String,
) -> Result<String> {
    let db = crate::state_utils::active_database(state)?;
    let device = crate::device::commands::resolve_vault_device_uuid(app, &db).await?;
    match db
        .read(move |r| crate::chat::reply_language::read_spoken(r, device))
        .await
    {
        Ok(fixed) => Ok(fixed.map_or(language, |fixed| fixed.code().to_owned())),
        Err(error) => {
            log::warn!("assistant: could not read the conversation language: {error}");
            Ok(language)
        }
    }
}

/// Stores `value` under `key` for this device. A failure is logged: the switch itself stands, it
/// is only not restored after the next unlock.
async fn remember(app: &AppHandle, state: &State<'_, AppState>, key: &'static str, value: bool) {
    let stored = async {
        let db = crate::state_utils::active_database(state)?;
        let device = crate::device::commands::resolve_vault_device_uuid(app, &db).await?;
        write_switch(&db, device, key, value).await
    }
    .await;
    if let Err(error) = stored {
        log::warn!("assistant: could not store {key}: {error}");
    }
}

/// Writes a switch of the assistant as the device preference `key` (`"true"` / `"false"`).
pub(super) async fn write_switch(
    db: &crate::vault_gate::VaultDb,
    device: Uuid,
    key: &'static str,
    value: bool,
) -> Result<()> {
    let value = if value { "true" } else { "false" };
    db.write(move |tx| {
        preferences::insert_or_update(tx, PrefScope::Device(device), key, value).map(|_| ())
    })
    .await?;
    Ok(())
}

/// Applies a saved speech-model preference to an open conversation at its next sentence.
#[tauri::command]
pub async fn assistant_apply_speech_model(
    app: AppHandle,
    state: State<'_, AppState>,
    driver: State<'_, AssistantDriver>,
    language: String,
) -> Result<()> {
    let gate = state.gate().clone();
    let (reply, replied) = oneshot::channel();
    driver.send(&app, &gate, Msg::RefreshSpeechModel { language, reply })?;
    gate.run(replied).await?.map_err(|_| closing())??;
    Ok(())
}

/// "Gespräch beenden" (FR-014, FR-039): ends the conversation, also a running round.
#[tauri::command]
pub async fn assistant_end_conversation(
    app: AppHandle,
    state: State<'_, AppState>,
    driver: State<'_, AssistantDriver>,
) -> Result<()> {
    let gate = state.gate().clone();
    gate.run(driver.handle(&app, &gate, Input::End)).await?
}

/// Mute on or off (US9). Muted, haex neither listens nor speaks; answers show in the window.
#[tauri::command]
pub async fn assistant_set_muted(
    app: AppHandle,
    state: State<'_, AppState>,
    driver: State<'_, AssistantDriver>,
    muted: bool,
) -> Result<StateWire> {
    let gate = state.gate().clone();
    gate.run(driver.handle(&app, &gate, Input::Mute(muted)))
        .await??;
    remember(&app, &state, PREF_MUTED, muted).await;
    Ok(driver.state())
}
