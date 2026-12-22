//! Hands an event to the conversation and carries out what it decides: listening, speaking, turns and transcript entries.

use super::super::approval::{self, Reply};
use super::super::conversation::{Effect, Event, Line, Phase, QuestionKind, Utterance};
use super::super::phrases;
use super::super::tones::ToneId;
use super::super::turn::Output;
use super::{Answer, Core, Note, Ports};
use crate::storage::voice_transcript::{EntryKind, Outcome, Speaker};
use std::time::Instant;

impl Core {
    pub(super) fn classify(&self, text: String) -> Utterance {
        if phrases::stop(&text).is_some() {
            Utterance::Stop
        } else if phrases::is_end(&self.language, &text) {
            Utterance::End
        } else if phrases::is_empty(&self.language, &text) {
            Utterance::Empty
        } else if self.awaits_approval() {
            match approval::classify(&self.language, &text) {
                Reply::Yes => Utterance::Decision(true),
                Reply::No => Utterance::Decision(false),
                Reply::Unclear => Utterance::Unclear,
            }
        } else {
            Utterance::Request(text)
        }
    }

    fn awaits_approval(&self) -> bool {
        self.state.phase() == Phase::AwaitingAnswer
            && self
                .state
                .open_question()
                .is_some_and(|q| q.kind == QuestionKind::Approval)
    }

    /// An approval was decided, by voice or in a window: its question is over and the transcript
    /// says how it ended.
    pub(super) fn approval_decided(
        &mut self,
        id: String,
        allow: bool,
        now: Instant,
        ports: &mut dyn Ports,
    ) {
        let outcome = decided(allow);
        for note in &mut self.pending_notes {
            if note.ref_id.as_ref() == Some(&id) && note.outcome == Some(Outcome::Open) {
                note.outcome = Some(outcome.clone());
            }
        }
        ports.settle_question(id.clone(), outcome);
        self.drive(Event::QuestionResolved(id), now, ports);
    }

    pub(super) fn turn_output(&mut self, output: Output, now: Instant, ports: &mut dyn Ports) {
        match output {
            Output::Say(sentence) => {
                let ticket = if self.speak_answer {
                    self.remember(&sentence);
                    self.said = ports.say_answer(sentence.clone());
                    self.said
                } else {
                    0
                };
                let answer = self.answer.get_or_insert_with(|| Answer {
                    at: now,
                    text: String::new(),
                    sentences: Vec::new(),
                    turn_ended: false,
                });
                if !answer.text.is_empty() {
                    answer.text.push(' ');
                }
                answer.text.push_str(&sentence);
                answer.sentences.push((ticket, answer.text.chars().count()));
            }
            Output::Event(Event::TurnEnded) => {
                ports.finish_answer();
                if let Some(answer) = &mut self.answer {
                    answer.turn_ended = true;
                }
                self.answer_over_if_done(ports);
                self.drive(Event::TurnEnded, now, ports);
            }
            Output::Event(event) => self.drive(event, now, ports),
            Output::SpokeDelegateNotice => {
                if let Some(c) = &mut self.state.conversation {
                    c.spoke_delegate_notice = true;
                }
            }
        }
    }

    /// Hands `event` to the conversation and carries out what it decides.
    pub(super) fn drive(&mut self, event: Event, now: Instant, ports: &mut dyn Ports) {
        for effect in self.state.handle(event, now) {
            self.apply(effect, now, ports);
        }
    }

    pub(super) fn apply(&mut self, effect: Effect, now: Instant, ports: &mut dyn Ports) {
        match effect {
            // Without the wake word the listening tone of the conversation that starts at once
            // says that haex is on.
            Effect::Tone(ToneId::ModeOn) if !self.wake_word => {}
            Effect::Tone(tone) => {
                let length = ports.tone(tone);
                self.tones_until = self.tones_until.max(now) + length;
            }
            Effect::Listen => {
                // A listener running now would hear what haex says next.
                self.stop_listener(ports);
                self.listen_wanted = true;
            }
            Effect::StopListening => {
                self.listen_wanted = false;
                self.stop_listener(ports);
            }
            Effect::StartTurn { thread_id, text } => {
                self.answer_over(ports);
                self.round += 1;
                self.speak_answer = false;
                let due = self
                    .state
                    .conversation
                    .as_ref()
                    .is_none_or(|c| !c.spoke_delegate_notice);
                ports.start_turn(self.round, thread_id, text, due);
            }
            Effect::Decide { id, allow } => ports.decide(&id, allow),
            // Spoken choices come with T089; until then the window answers.
            Effect::AnswerQuestion { id, .. } => {
                log::info!("assistant: spoken answer to question {id} is left to the window");
            }
            Effect::AskQuestion(id) => {
                // What was said before the question is over.
                self.answer_over(ports);
                let question = self
                    .state
                    .conversation
                    .as_ref()
                    .and_then(|c| c.open_questions.iter().find(|q| q.id == id))
                    .map(|q| (q.text.clone(), q.kind));
                if let Some((text, kind)) = question {
                    self.said = ports.say(text.clone());
                    let kind = match kind {
                        QuestionKind::Approval => EntryKind::ApprovalQuestion,
                        QuestionKind::Choice | QuestionKind::Screen => EntryKind::ChoiceQuestion,
                    };
                    let mut note = Note::new(now, Speaker::Haex, kind, text);
                    note.outcome = Some(Outcome::Open);
                    note.ref_id = Some(id);
                    self.note(note, ports);
                }
            }
            Effect::AbortTurn => {
                self.answer_over(ports);
                ports.abort_turn();
                self.round += 1;
                self.speak_answer = false;
            }
            Effect::StopOutput => {
                self.answer_over(ports);
                ports.stop_output();
                self.speak_answer = false;
            }
            Effect::SpeakAnswer => self.speak_answer = true,
            Effect::ShowAnswer => self.speak_answer = false,
            Effect::Say(line) => {
                // The progress announcement and the summary after an active end come with PR E.
                let text = match line {
                    Line::Repeat => Some(phrases::repeat(&self.language)),
                    Line::Goodbye => Some(phrases::goodbye(&self.language)),
                    Line::YesOrNo => Some(phrases::yes_or_no(&self.language)),
                    Line::NoClearYes => Some(phrases::no_clear_yes(&self.language)),
                    Line::Progress | Line::DoneSoFar => None,
                };
                if let Some(text) = text {
                    self.said = ports.say(text.clone());
                    let note = Note::new(now, Speaker::Haex, EntryKind::Announcement, text);
                    self.note(note, ports);
                }
            }
            Effect::Ended { thread_id } => {
                self.answer_over(ports);
                self.ended_thread = thread_id;
                match thread_id {
                    Some(thread_id) => {
                        for note in std::mem::take(&mut self.pending_notes) {
                            ports.record(thread_id, note);
                        }
                    }
                    // Nothing understandable was said: no thread, no transcript (FR-019).
                    None => self.pending_notes.clear(),
                }
                self.listen_wanted = false;
                self.close_when_quiet = true;
            }
        }
    }
}

pub(super) fn decided(allow: bool) -> Outcome {
    if allow {
        Outcome::Approved
    } else {
        Outcome::Declined
    }
}
