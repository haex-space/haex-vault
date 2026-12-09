//! How open questions are kept, ordered, answered and dropped during a conversation.

use super::*;

#[test]
fn an_open_question_keeps_listening_for_its_answer() {
    let mut run = Run::asking(0);
    run.send(Event::Question(question("r1")), 1_000);
    assert_eq!(run.phase(), Phase::AwaitingAnswer);
    assert_eq!(run.state.next_deadline(), None);
    assert!(run.send(Event::Tick, HOUR).is_empty());
    assert_eq!(run.state.open_question().map(|q| q.id.as_str()), Some("r1"));
    let effects = run.send(request("ja"), HOUR + 1);
    assert!(effects.contains(&Effect::AnswerQuestion {
        id: "r1".to_owned(),
        text: "ja".to_owned()
    }));
}

#[test]
fn an_open_question_is_asked_first_on_the_next_wake_word_and_answered_by_voice() {
    let mut run = Run::asking(0);
    assert_eq!(
        run.send(Event::Question(question("r1")), 1_000),
        [
            Effect::StopListening,
            Effect::Tone(ToneId::Question),
            Effect::AskQuestion("r1".to_owned()),
            Effect::Listen,
        ]
    );
    assert_eq!(
        run.send(Event::Wake, 60_000),
        [
            Effect::Tone(ToneId::Question),
            Effect::AskQuestion("r1".to_owned()),
            Effect::Listen,
        ]
    );
    assert_eq!(
        run.send(request("ja, senden"), 62_000),
        [
            Effect::Tone(ToneId::Understood),
            Effect::StopListening,
            Effect::AnswerQuestion {
                id: "r1".to_owned(),
                text: "ja, senden".to_owned()
            },
            Effect::Listen,
        ]
    );
    assert_eq!(run.phase(), Phase::Thinking, "the turn goes on");
    assert_eq!(run.state.open_question(), None);
}

#[test]
fn questions_are_asked_in_order() {
    let mut run = Run::asking(0);
    run.send(Event::Question(question("r1")), 1_000);
    assert!(run.send(Event::Question(question("r2")), 1_100).is_empty());
    let effects = run.send(request("ja"), 2_000);
    assert!(effects.contains(&Effect::AskQuestion("r2".to_owned())));
    assert_eq!(run.phase(), Phase::AwaitingAnswer);
}

#[test]
fn resolving_a_queued_question_does_not_repeat_the_current_question() {
    let mut run = Run::asking(0);
    run.send(Event::Question(question("r1")), 1_000);
    run.send(Event::Question(question("r2")), 1_100);

    assert!(run
        .send(Event::QuestionResolved("r2".to_owned()), 1_200)
        .is_empty());
    assert_eq!(run.state.open_question().map(|q| q.id.as_str()), Some("r1"));
}

#[test]
fn a_late_question_from_an_aborted_turn_is_ignored() {
    let mut run = Run::asking(0);
    run.send(Event::Stop, 900);

    assert!(run
        .send(Event::Question(question("stale")), 1_000)
        .is_empty());
    assert_eq!(run.state.open_question(), None);
    assert_eq!(run.phase(), Phase::FollowUp);
}

#[test]
fn a_question_answered_in_the_window_lets_the_turn_go_on() {
    let mut run = Run::asking(0);
    run.send(Event::Question(question("r1")), 1_000);
    assert!(run
        .send(Event::QuestionResolved("other".to_owned()), 1_500)
        .is_empty());
    assert_eq!(
        run.send(Event::QuestionResolved("r1".to_owned()), 2_000),
        [Effect::Listen],
        "listening goes on while the round runs"
    );
    assert_eq!(run.phase(), Phase::Thinking);
}

#[test]
fn a_question_asked_while_speaking_comes_after_the_answer_so_far() {
    let mut run = Run::asking(0);
    run.send(Event::FirstWords, 500);
    assert!(run.send(Event::Question(question("r1")), 800).is_empty());
    assert_eq!(run.phase(), Phase::Speaking);
    assert_eq!(
        run.send(Event::OutputDone, 2_000),
        [
            Effect::Tone(ToneId::Question),
            Effect::AskQuestion("r1".to_owned()),
            Effect::Listen,
        ]
    );
    assert_eq!(run.phase(), Phase::AwaitingAnswer);
}
