//! The user's controls of a running conversation: mute, pause, resuming to listen and ending it.

use super::super::tones::ToneId;
use super::{AssistantState, Effect, Mode, Phase};
use std::time::Instant;

impl AssistantState {
    pub(super) fn mute(&mut self, on: bool, now: Instant, out: &mut Vec<Effect>) {
        let Mode::On { muted, paused } = self.mode else {
            return;
        };
        if muted == on {
            return;
        }
        self.mode = Mode::On { muted: on, paused };
        if !on {
            out.push(Effect::Tone(ToneId::Unmuted));
            self.resume_listening(out);
            return;
        }
        out.push(Effect::Tone(ToneId::Muted));
        // Muting ends a conversation only when no round runs (FR-014).
        let ends = self
            .conversation
            .as_ref()
            .is_some_and(|c| !c.running_turn && c.open_questions.is_empty());
        if ends {
            self.end(now, out);
        } else {
            out.push(Effect::StopListening);
            self.hold(out);
        }
    }

    pub(super) fn pause(&mut self, on: bool, out: &mut Vec<Effect>) {
        let Mode::On { muted, paused } = self.mode else {
            return;
        };
        if paused == on {
            return;
        }
        self.mode = Mode::On { muted, paused: on };
        if on {
            out.push(Effect::StopListening);
            self.hold(out);
        } else {
            self.resume_listening(out);
        }
    }

    /// Muted or paused with the conversation kept: nothing speaks or listens, no window runs.
    pub(super) fn hold(&mut self, out: &mut Vec<Effect>) {
        let Some(c) = &mut self.conversation else {
            return;
        };
        if c.speaking {
            out.push(Effect::StopOutput);
            c.speaking = false;
        }
        c.phase = match c.phase {
            // A turn that asked while haex spoke waits for that answer: unless it goes to
            // `AwaitingAnswer` here, the question is never asked.
            Phase::Speaking if c.running_turn && c.open_questions.is_empty() => Phase::Working,
            Phase::Speaking | Phase::Listening => {
                if c.open_questions.is_empty() {
                    Phase::FollowUp
                } else {
                    Phase::AwaitingAnswer
                }
            }
            other => other,
        };
    }

    /// After mute or pause ends: listen again (FR-040). A question haex already asked is not
    /// repeated on its own; the next wake word asks it. One nobody has heard yet is asked now, so
    /// that a "ja" said to someone else never answers it.
    pub(super) fn resume_listening(&mut self, out: &mut Vec<Effect>) {
        if !self.listens() {
            return;
        }
        let Some(c) = &self.conversation else {
            return;
        };
        let unheard = c
            .open_questions
            .front()
            .is_some_and(|q| c.asked.as_ref() != Some(&q.id));
        if c.phase == Phase::AwaitingAnswer && unheard {
            self.ask_first_question(out);
            return;
        }
        if matches!(
            c.phase,
            Phase::FollowUp | Phase::AwaitingAnswer | Phase::Thinking | Phase::Working
        ) {
            out.push(Effect::Listen);
        }
    }
}

impl AssistantState {
    /// Ends the conversation: aborts a running round (FR-039), stops output and listening, and
    /// remembers the thread for the continuation window.
    pub(super) fn end(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let Some(c) = self.conversation.take() else {
            return;
        };
        if c.speaking {
            out.push(Effect::StopOutput);
        }
        if c.running_turn {
            out.push(Effect::AbortTurn);
        }
        out.push(Effect::StopListening);
        if let Some(id) = c.thread_id {
            self.last_ended = Some((id, now));
        }
        out.push(Effect::Ended {
            thread_id: c.thread_id,
        });
    }
}
