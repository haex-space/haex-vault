//! Voice control Tauri commands (spec 008-voice-control-stt, T009/T013):
//! start/stop/cancel a recording and dispatch the completed buffer to the
//! selected local STT adapter (Parakeet). Registered unconditionally in
//! `lib.rs::run()`'s `generate_handler!` list; a `--no-default-features`
//! (no `voice`) build compiles the stub variants below instead of failing
//! to register the command names at all — matching the existing
//! `#[cfg(feature = "voice")]` pattern in `chat::model_loading::load_model_inner`.
//!
//! US3 (choosing an external transcription provider) is not implemented
//! yet: every recording dispatches to the bundled local adapter
//! unconditionally. US2 (the "stop"/"halt"/"abbrechen" fast path
//! cancelling an in-progress assistant turn) is also not implemented yet —
//! `match_interrupt` still runs on the final transcript so the wire shape
//! matches the contract, but nothing consumes `interrupt` to actually
//! cancel anything, and the frontend does not yet suppress `text` for it
//! (T019/T020).

#[cfg(feature = "voice")]
mod imp;

#[cfg(all(test, feature = "voice"))]
#[path = "voice_tests.rs"]
mod voice_tests;

#[cfg(feature = "voice")]
pub use imp::{
    cancel_voice_recording, invalidate_stt_model_cache, start_voice_recording,
    stop_voice_recording, TranscriptionResultWire, VoiceState,
};
#[cfg(feature = "voice")]
pub(crate) use imp::{ensure_microphone, resolve_stt_catalog_entry};

#[cfg(not(feature = "voice"))]
#[path = "voice_stub.rs"]
mod stub;

#[cfg(not(feature = "voice"))]
pub use stub::{
    cancel_voice_recording, invalidate_stt_model_cache, start_voice_recording,
    stop_voice_recording, VoiceState,
};

#[cfg(not(feature = "voice"))]
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionResultWire {
    pub text: String,
    pub interrupt: Option<()>,
}
