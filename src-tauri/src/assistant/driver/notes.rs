//! The transcript entries the driver collects: the thread they go to, utterances and the answer noted so far.

use super::super::conversation::{Phase, QuestionKind, Utterance};
use super::{Core, Note, Ports};
use crate::storage::voice_transcript::{EntryKind, Outcome, Speaker};
use std::time::Instant;
use uuid::Uuid;

impl Core {
    /// The thread notes go to: the conversation's, or the one that just ended.
    pub(super) fn notes_thread(&self) -> Option<Uuid> {
        match &self.state.conversation {
            Some(c) => c.thread_id,
            None => self.ended_thread,
        }
    }

    pub(super) fn note(&mut self, note: Note, ports: &mut dyn Ports) {
        match self.notes_thread() {
            Some(thread_id) => ports.record(thread_id, note),
            None => self.pending_notes.push(note),
        }
    }

    pub(super) fn flush_notes(&mut self, ports: &mut dyn Ports) {
        if self.pending_notes.is_empty() {
            return;
        }
        if let Some(thread_id) = self.notes_thread() {
            for note in std::mem::take(&mut self.pending_notes) {
                ports.record(thread_id, note);
            }
        }
    }

    pub(super) fn note_utterance(
        &mut self,
        utterance: &Utterance,
        text: String,
        now: Instant,
        ports: &mut dyn Ports,
    ) {
        let question = self
            .state
            .open_question()
            .filter(|_| self.state.phase() == Phase::AwaitingAnswer)
            .map(|q| (q.id.clone(), q.kind));
        let choice = matches!(question, Some((_, QuestionKind::Choice)));
        let question = question.map(|(id, _)| id);
        let (kind, ref_id) = match (utterance, question) {
            (Utterance::Answer(_) | Utterance::Narrowed(_), question) => {
                (EntryKind::ChoiceAnswer, question)
            }
            (Utterance::Unclear, question) if choice => (EntryKind::ChoiceAnswer, question),
            (Utterance::Decision(_) | Utterance::Unclear, question) => {
                (EntryKind::ApprovalAnswer, question)
            }
            (Utterance::Request(_), _) => (EntryKind::Utterance, None),
            (Utterance::Empty, _) => (EntryKind::NotUnderstood, None),
            (Utterance::End, _) => (EntryKind::Closing, None),
            (Utterance::Stop, _) => (EntryKind::Stop, None),
        };
        let mut note = Note::new(now, Speaker::User, kind, text);
        note.ref_id = ref_id;
        let answers = matches!(utterance, Utterance::Decision(_) | Utterance::Answer(_));
        if answers && note.ref_id.is_some() {
            // Settled with its question: a window may have been faster, or the step cancelled.
            note.outcome = Some(Outcome::Open);
        }
        self.note(note, ports);
    }

    /// Notes the answer once its turn ended and everything spoken of it has sounded.
    pub(super) fn answer_over_if_done(&mut self, ports: &mut dyn Ports) {
        let done = self.answer.as_ref().is_some_and(|a| {
            a.turn_ended
                && a.sentences
                    .iter()
                    .all(|(ticket, _)| *ticket == 0 || *ticket <= self.played)
        });
        if done {
            self.answer_over(ports);
        }
    }

    /// Notes the answer so far: its full text and, unless all of it sounded, how far haex spoke.
    pub(super) fn answer_over(&mut self, ports: &mut dyn Ports) {
        let Some(answer) = self.answer.take() else {
            return;
        };
        if answer.text.is_empty() {
            return;
        }
        let played = self.played;
        let spoken = answer
            .sentences
            .iter()
            .take_while(|(ticket, _)| *ticket != 0 && *ticket <= played)
            .last()
            .map_or(0, |(_, end)| *end);
        let all = answer.sentences.last().map_or(0, |(_, end)| *end);
        let mut note = Note::new(answer.at, Speaker::Haex, EntryKind::Answer, answer.text);
        note.spoken_until = (spoken < all).then_some(spoken as i64);
        self.note(note, ports);
    }
}
