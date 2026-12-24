//! How the machine takes a wake word, an utterance, a barge-in, a stop word and the first words of an answer.

use super::super::tones::ToneId;
use super::{
    AssistantState, Conversation, Effect, Line, Phase, QuestionKind, Utterance, LISTENING,
};
use crate::chat::choices::ChoiceAnswer;
use std::time::Instant;

impl AssistantState {
    pub(super) fn listens(&self) -> bool {
        self.mode == LISTENING
    }

    pub(super) fn wake(&mut self, now: Instant, out: &mut Vec<Effect>) {
        if !self.listens() {
            return;
        }
        let Some(phase) = self.conversation.as_ref().map(|c| c.phase) else {
            let continue_for = self.timing.continue_for;
            let thread_id = self
                .last_ended
                .filter(|(_, at)| {
                    !continue_for.is_zero() && now.saturating_duration_since(*at) <= continue_for
                })
                .map(|(id, _)| id);
            self.conversation = Some(Conversation::new(thread_id, Phase::Listening));
            out.extend([Effect::Tone(ToneId::Listening), Effect::Listen]);
            return;
        };
        match phase {
            // An open question is asked again first (FR-040).
            Phase::AwaitingAnswer => self.ask_first_question(out),
            Phase::FollowUp => {
                if let Some(c) = &mut self.conversation {
                    c.phase = Phase::Listening;
                }
                out.extend([Effect::Tone(ToneId::Listening), Effect::Listen]);
            }
            // In keyword-only echo mode the wake word is how the user barges in (FR-016).
            Phase::Speaking => self.barge_in(out),
            _ => {}
        }
    }

    /// Speaks the first open question and listens for the answer.
    pub(super) fn ask_first_question(&mut self, out: &mut Vec<Effect>) {
        let Some(c) = &mut self.conversation else {
            return;
        };
        c.unclear_once = false;
        let Some(q) = c.open_questions.front() else {
            return;
        };
        c.asked = Some(q.id.clone());
        out.extend([
            Effect::Tone(ToneId::Question),
            Effect::AskQuestion(q.id.clone()),
            Effect::Listen,
        ]);
    }

    pub(super) fn utterance(&mut self, utterance: Utterance, now: Instant, out: &mut Vec<Effect>) {
        let Some(c) = &mut self.conversation else {
            return;
        };
        let busy = matches!(c.phase, Phase::Thinking | Phase::Working);
        let accepts = busy
            || matches!(
                c.phase,
                Phase::Listening | Phase::FollowUp | Phase::AwaitingAnswer
            );
        if !accepts {
            return;
        }
        // haex keeps listening while a round runs (operator 2026-11-06): a stop word aborts it
        // (FR-017), an end phrase ends the conversation, and a request waits for the round to be
        // over; nothing is said, so "Wie bitte?" never talks over the work.
        if busy {
            match utterance {
                Utterance::Request(text) => {
                    c.queued.push(text);
                    out.extend([Effect::Tone(ToneId::Understood), Effect::Listen]);
                    return;
                }
                Utterance::Empty => {
                    out.push(Effect::Listen);
                    return;
                }
                // The caller only hears these while haex waits for an answer.
                Utterance::Decision(_)
                | Utterance::Answer(_)
                | Utterance::Narrowed(_)
                | Utterance::Unclear => return,
                Utterance::End | Utterance::Stop => {}
            }
        }
        let choice = c
            .open_questions
            .front()
            .is_some_and(|q| q.kind == QuestionKind::Choice);
        match utterance {
            // The caller hears every utterance as an answer while haex waits for one, and only then.
            Utterance::Request(_) if c.phase == Phase::AwaitingAnswer => {}
            Utterance::Decision(_)
            | Utterance::Answer(_)
            | Utterance::Narrowed(_)
            | Utterance::Unclear
                if c.phase != Phase::AwaitingAnswer => {}
            Utterance::Answer(answer) => {
                out.extend([Effect::Tone(ToneId::Understood), Effect::StopListening]);
                self.answered(|id| Effect::AnswerQuestion { id, answer }, now, out);
            }
            Utterance::Narrowed(question) => {
                if let Some(first) = c.open_questions.front_mut().filter(|q| q.id == question.id) {
                    *first = question;
                }
                out.push(Effect::StopListening);
                self.ask_first_question(out);
            }
            Utterance::Decision(allow) => {
                out.extend([Effect::Tone(ToneId::Understood), Effect::StopListening]);
                self.answered(|id| Effect::Decide { id, allow }, now, out);
            }
            // Only a window can approve this one: say so again and leave it open.
            Utterance::Unclear
                if c.open_questions
                    .front()
                    .is_some_and(|q| q.kind == QuestionKind::Screen) =>
            {
                out.push(Effect::StopListening);
                self.ask_first_question(out);
            }
            Utterance::Unclear if !c.unclear_once => {
                c.unclear_once = true;
                let line = if choice {
                    Line::WhichChoice
                } else {
                    Line::YesOrNo
                };
                out.extend([
                    Effect::Tone(ToneId::NotUnderstood),
                    Effect::Say(line),
                    Effect::Listen,
                ]);
            }
            Utterance::Unclear if choice => {
                out.extend([
                    Effect::Tone(ToneId::NotUnderstood),
                    Effect::StopListening,
                    Effect::Say(Line::NoChoice),
                ]);
                let answer = ChoiceAnswer::Cancel;
                self.answered(|id| Effect::AnswerQuestion { id, answer }, now, out);
            }
            Utterance::Unclear => {
                out.extend([
                    Effect::Tone(ToneId::NotUnderstood),
                    Effect::StopListening,
                    Effect::Say(Line::NoClearYes),
                ]);
                self.answered(|id| Effect::Decide { id, allow: false }, now, out);
            }
            Utterance::Request(text) => {
                c.phase = Phase::Thinking;
                c.running_turn = true;
                c.round_started = Some(now);
                // Listening goes on while the round runs, once the tone has sounded.
                out.extend([
                    Effect::Tone(ToneId::Understood),
                    Effect::Listen,
                    Effect::StartTurn {
                        thread_id: c.thread_id,
                        text,
                    },
                ]);
            }
            Utterance::Empty => {
                if c.phase == Phase::Listening {
                    c.phase = Phase::FollowUp;
                }
                out.extend([
                    Effect::Tone(ToneId::NotUnderstood),
                    Effect::Say(Line::Repeat),
                    Effect::Listen,
                ]);
            }
            Utterance::End => {
                self.end(now, out);
                out.extend([
                    Effect::Say(Line::Goodbye),
                    Effect::Tone(ToneId::ConversationEnd),
                ]);
            }
            Utterance::Stop => self.stop(now, out),
        }
    }

    /// The first open question has its answer: carry it out with `effect` and ask the next one, or
    /// let the round go on.
    fn answered(
        &mut self,
        effect: impl FnOnce(String) -> Effect,
        now: Instant,
        out: &mut Vec<Effect>,
    ) {
        let Some(c) = &mut self.conversation else {
            return;
        };
        let Some(q) = c.open_questions.pop_front() else {
            return;
        };
        out.push(effect(q.id));
        if !c.open_questions.is_empty() {
            self.ask_first_question(out);
        } else if c.running_turn {
            c.phase = Phase::Thinking;
            c.round_started = Some(now);
            out.push(Effect::Listen);
        } else {
            self.after_round(now, out);
        }
    }

    pub(super) fn barge_in(&mut self, out: &mut Vec<Effect>) {
        if !self.listens() {
            return;
        }
        let Some(c) = &mut self.conversation else {
            return;
        };
        if c.phase != Phase::Speaking {
            return;
        }
        out.push(Effect::StopOutput);
        c.speaking = false;
        if c.running_turn {
            out.push(Effect::AbortTurn);
            c.running_turn = false;
            c.open_questions.clear();
        }
        c.phase = Phase::Listening;
        c.round_started = None;
        out.extend([Effect::Tone(ToneId::Listening), Effect::Listen]);
    }

    /// A stop word: aborts the round with its output and tool calls, the conversation stays open
    /// (FR-017). Questions of the aborted round go with it.
    pub(super) fn stop(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let Some(c) = &mut self.conversation else {
            return;
        };
        // A stop word aborts the requests said meanwhile too.
        c.queued.clear();
        if !c.running_turn && !c.speaking {
            if matches!(c.phase, Phase::Listening | Phase::FollowUp) {
                c.phase = Phase::FollowUp;
                out.push(Effect::Listen);
            }
            return;
        }
        if c.speaking {
            out.push(Effect::StopOutput);
            c.speaking = false;
        }
        if c.running_turn {
            out.push(Effect::AbortTurn);
            c.running_turn = false;
            c.open_questions.clear();
        }
        out.push(Effect::Tone(ToneId::Aborted));
        c.round_started = None;
        self.after_round(now, out);
    }

    /// Words are ready to speak: the first of the answer, or more after the output ran dry.
    pub(super) fn first_words(&mut self, out: &mut Vec<Effect>) {
        let listens = self.listens();
        let Some(c) = &mut self.conversation else {
            return;
        };
        if !c.running_turn {
            return;
        }
        c.round_started = None;
        if !listens {
            out.push(Effect::ShowAnswer);
            return;
        }
        c.speaking = true;
        match c.phase {
            Phase::Speaking => return,
            // Without echo cancellation (PR G) haex would hear itself: no listening while it
            // speaks.
            Phase::Thinking | Phase::Working => out.push(Effect::StopListening),
            // The answer arrives while haex waits for something else (FR-040).
            _ => {
                out.extend([Effect::StopListening, Effect::Tone(ToneId::Attention)]);
            }
        }
        c.phase = Phase::Speaking;
        out.push(Effect::SpeakAnswer);
    }
}
