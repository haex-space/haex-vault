//! The state the window asks for, as `AssistantStateWire` of the contract, with the echo mode and the open question.

use super::super::conversation::{AssistantState, Mode, Phase, QuestionKind, Timing};
use serde::Serialize;
use uuid::Uuid;

/// `AssistantStateWire` of contracts/tauri-commands.md.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StateWire {
    pub enabled: bool,
    pub muted: bool,
    pub paused: bool,
    pub phase: Phase,
    pub thread_id: Option<Uuid>,
    pub external_tts: bool,
    pub external_stt: bool,
    pub echo_mode: EchoMode,
    pub open_question: Option<QuestionWire>,
}

/// How speech during output is taken (FR-016): `Full` where the stream cancels haex's own output
/// (any speech interrupts), `KeywordOnly` elsewhere (only the wake word, PR D, and switching off).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EchoMode {
    Full,
    KeywordOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuestionWire {
    pub kind: QuestionKind,
    pub text: String,
}

impl StateWire {
    pub fn of(state: &AssistantState) -> Self {
        Self {
            enabled: state.mode != Mode::Off,
            muted: state.muted(),
            paused: state.paused(),
            phase: state.phase(),
            thread_id: state.conversation.as_ref().and_then(|c| c.thread_id),
            external_tts: false,
            external_stt: false,
            echo_mode: EchoMode::KeywordOnly,
            open_question: state.open_question().map(|q| QuestionWire {
                kind: q.kind,
                text: q.text.clone(),
            }),
        }
    }

    /// The state before the assistant ran at all.
    pub fn off() -> Self {
        Self::of(&AssistantState::new(Timing::default()))
    }
}
