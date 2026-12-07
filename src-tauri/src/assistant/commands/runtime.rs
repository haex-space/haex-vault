//! The task that runs the assistant: its inbox loop, error payloads, the fallback notice and switching the assistant on.

use super::super::assets;
use super::super::driver::{Core, Input};
use super::{open_audio, Msg, RealPorts};
use crate::error::{HaexError, Result};
use crate::local_time::Clock;
use crate::tts::{self};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tauri::AppHandle;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// `{kind, message}` of `assistant-error`; `kind` is the error's wire kind.
pub(super) fn error_payload(error: &HaexError) -> serde_json::Value {
    let kind = serde_json::to_value(error)
        .ok()
        .and_then(|value| value.get("kind").cloned())
        .unwrap_or_else(|| serde_json::Value::from("unknown"));
    serde_json::json!({ "kind": kind, "message": error.to_string() })
}

pub(super) fn closing() -> HaexError {
    HaexError::InvalidInput {
        reason: "the vault is closing".into(),
    }
}

/// Emits the selected model's fallback notice at most once per conversation.
pub(super) fn make_fallback_notice(
    app: &AppHandle,
    chosen: &'static tts::catalog::TtsCatalogEntry,
    sent: &Arc<AtomicBool>,
) -> Arc<dyn Fn(tts::commands::FallbackReason) + Send + Sync> {
    let app = app.clone();
    let sent = Arc::clone(sent);
    Arc::new(move |reason| {
        if !sent.swap(true, Ordering::AcqRel) {
            tts::commands::emit_fallback(&app, reason, chosen);
        }
    })
}

pub(super) async fn run(
    mut core: Core,
    mut ports: RealPorts,
    mut messages: mpsc::UnboundedReceiver<Msg>,
    closing: CancellationToken,
) {
    loop {
        let wakeup = core.next_wakeup();
        let sleep = async {
            match wakeup {
                Some(at) => tokio::time::sleep_until(at.into()).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = closing.cancelled() => {
                core.on(Input::VaultClosed, Instant::now(), &mut ports);
                return;
            }
            _ = sleep => core.on(Input::Tick, Instant::now(), &mut ports),
            msg = messages.recv() => {
                let Some(msg) = msg else {
                    core.on(Input::VaultClosed, Instant::now(), &mut ports);
                    return;
                };
                match msg {
                    Msg::SetEnabled { enabled, language, clock, reply } => {
                        let result = if enabled {
                            switch_on(&mut core, &mut ports, language, clock).await
                        } else {
                            core.on(Input::SwitchOff, Instant::now(), &mut ports);
                            Ok(())
                        };
                        let _ = reply.send(result);
                    }
                    Msg::RefreshSpeechModel { language, reply } => {
                        let result = ports.refresh_speech_model(&language).await;
                        let _ = reply.send(result);
                    }
                    Msg::Input(input) => core.on(input, Instant::now(), &mut ports),
                    Msg::Played { session, ticket } => {
                        if session == ports.session {
                            core.on(Input::Played(ticket), Instant::now(), &mut ports);
                        }
                    }
                    Msg::Utterance { listener, utterance } => ports.transcribe(listener, utterance),
                    Msg::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        }
    }
}

/// Switching on: opens microphone and speaker with the models of `language` unless they are open,
/// then switches the conversation on.
pub(super) async fn switch_on(
    core: &mut Core,
    ports: &mut RealPorts,
    language: String,
    clock: Clock,
) -> Result<()> {
    let language = assets::voice_language(&language).to_owned();
    ports.clock = clock;
    if !core.is_open() {
        let (audio, timing) = open_audio(ports, &language).await?;
        core.set_barge_in(audio.stream.cancels_echo());
        core.set_wake_word(audio.wake.is_some());
        ports.audio = Some(audio);
        ports.language = language.clone();
        core.prepare(&language, timing);
    }
    core.on(Input::SwitchOn, Instant::now(), ports);
    Ok(())
}
