//! How a round ends and what follows: the end of the turn and its output, the next open question and its resolution.

use super::{AssistantState, Effect, OpenQuestion, Phase};
use std::time::Instant;

impl AssistantState {
    pub(super) fn turn_ended(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let Some(c) = &mut self.conversation else {
            return;
        };
        if !c.running_turn {
            return;
        }
        c.running_turn = false;
        c.round_started = None;
        let over = match c.phase {
            // Nothing (more) to say.
            Phase::Thinking | Phase::Working => true,
            Phase::Speaking => !c.speaking,
            _ => false,
        };
        if over {
            self.after_round(now, out);
        }
    }

    pub(super) fn output_done(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let Some(c) = &mut self.conversation else {
            return;
        };
        c.speaking = false;
        // Over once the turn ended, or when the turn waits for a question asked while speaking.
        if c.phase == Phase::Speaking && (!c.running_turn || !c.open_questions.is_empty()) {
            self.after_round(now, out);
        }
    }

    /// The round is over: ask the next open question, or listen for the next utterance until the
    /// user sends haex to pause.
    pub(super) fn after_round(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let listens = self.listens();
        let Some(c) = &mut self.conversation else {
            return;
        };
        if !c.open_questions.is_empty() {
            c.phase = Phase::AwaitingAnswer;
            if listens {
                self.ask_first_question(out);
            }
            return;
        }
        // What the user asked while the round ran is the next round, at once and in one message
        // (operator 2026-11-06).
        if !c.queued.is_empty() {
            let text = std::mem::take(&mut c.queued).join(" ");
            c.phase = Phase::Thinking;
            c.running_turn = true;
            c.round_started = Some(now);
            out.push(Effect::StartTurn {
                thread_id: c.thread_id,
                text,
            });
            if listens {
                out.push(Effect::Listen);
            }
            return;
        }
        c.phase = Phase::FollowUp;
        // Muted or paused, haex listens again once that ends (FR-040).
        if listens {
            out.push(Effect::Listen);
        }
    }

    pub(super) fn question(&mut self, question: OpenQuestion, out: &mut Vec<Effect>) {
        let listens = self.listens();
        let Some(c) = &mut self.conversation else {
            return;
        };
        if !c.running_turn {
            return;
        }
        let first = c.open_questions.is_empty();
        c.open_questions.push_back(question);
        // Further questions wait for their turn; one asked while haex speaks comes after the
        // answer so far (`after_round`).
        if !first || c.phase == Phase::Speaking {
            return;
        }
        c.phase = Phase::AwaitingAnswer;
        c.round_started = None;
        if listens {
            out.push(Effect::StopListening);
            self.ask_first_question(out);
        }
    }

    pub(super) fn question_resolved(&mut self, id: &str, now: Instant, out: &mut Vec<Effect>) {
        let listens = self.listens();
        let Some(c) = &mut self.conversation else {
            return;
        };
        let before = c.open_questions.len();
        let was_first = c.open_questions.front().is_some_and(|q| q.id == id);
        c.open_questions.retain(|q| q.id != id);
        if c.open_questions.len() == before || c.phase != Phase::AwaitingAnswer {
            return;
        }
        if !c.open_questions.is_empty() {
            if listens && was_first {
                self.ask_first_question(out);
            }
        } else if c.running_turn {
            c.phase = Phase::Thinking;
            c.round_started = Some(now);
            out.push(if listens {
                Effect::Listen
            } else {
                Effect::StopListening
            });
        } else {
            self.after_round(now, out);
        }
    }
}
