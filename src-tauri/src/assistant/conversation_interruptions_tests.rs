//! How stop words and barging in abort a round or the output.

use super::*;

#[test]
fn a_stop_word_while_speaking_aborts_the_round_and_keeps_the_conversation() {
    let mut run = Run::asking(0);
    run.send(Event::FirstWords, 500);
    assert_eq!(
        run.send(Event::Stop, 900),
        [
            Effect::StopOutput,
            Effect::AbortTurn,
            Effect::Tone(ToneId::Aborted),
            Effect::Listen,
        ]
    );
    assert_eq!(run.phase(), Phase::FollowUp);
    assert!(
        run.send(Event::TurnEnded, 950).is_empty(),
        "already aborted"
    );
}

#[test]
fn a_stop_word_without_a_running_round_resumes_listening() {
    let mut run = Run::new();
    run.send(Event::SwitchOn, 0);
    run.send(Event::Wake, 100);

    assert_eq!(
        run.send(Event::Utterance(Utterance::Stop), 900),
        [Effect::Listen]
    );
    assert_eq!(run.phase(), Phase::FollowUp);
    assert_eq!(run.state.next_deadline(), None);
}

#[test]
fn a_stop_word_while_thinking_aborts_without_output() {
    let mut run = Run::asking(0);
    assert_eq!(
        run.send(Event::Stop, 900),
        [
            Effect::AbortTurn,
            Effect::Tone(ToneId::Aborted),
            Effect::Listen
        ]
    );
    assert_eq!(run.phase(), Phase::FollowUp);
}

#[test]
fn a_stop_word_while_awaiting_an_answer_aborts_the_round_with_its_question() {
    let mut run = Run::asking(0);
    run.send(Event::Question(question("r1")), 1_000);
    let effects = run.send(Event::Utterance(Utterance::Stop), 2_000);
    assert_eq!(
        effects,
        [
            Effect::AbortTurn,
            Effect::Tone(ToneId::Aborted),
            Effect::Listen
        ]
    );
    assert_eq!(run.phase(), Phase::FollowUp);
    assert_eq!(run.state.open_question(), None);
}

#[test]
fn barging_in_stops_the_output_and_listens() {
    let mut run = Run::asking(0);
    run.send(Event::FirstWords, 500);
    assert_eq!(
        run.send(Event::BargeIn, 900),
        [
            Effect::StopOutput,
            Effect::AbortTurn,
            Effect::Tone(ToneId::Listening),
            Effect::Listen,
        ]
    );
    assert_eq!(run.phase(), Phase::Listening);
    assert!(
        run.send(Event::BargeIn, 950).is_empty(),
        "only while speaking"
    );
}

#[test]
fn barging_in_discards_questions_from_the_aborted_turn() {
    let mut run = Run::asking(0);
    run.send(Event::FirstWords, 500);
    run.send(Event::Question(question("r1")), 600);

    run.send(Event::BargeIn, 900);

    assert_eq!(run.state.open_question(), None);
}

#[test]
fn ending_actively_aborts_a_running_round_and_says_what_was_done() {
    let mut run = Run::asking(0);
    run.send(Event::Tick, 5_000);
    assert_eq!(
        run.send(Event::EndConversation, 6_000),
        [
            Effect::AbortTurn,
            Effect::StopListening,
            Effect::Ended { thread_id: None },
            Effect::Say(Line::DoneSoFar),
            Effect::Tone(ToneId::ConversationEnd),
        ]
    );
    assert_eq!(run.phase(), Phase::Ready);
}
