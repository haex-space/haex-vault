//! Tests of the register: one answer per question, the end with the asker, and the changes.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use super::*;

fn facts() -> Facts {
    let asker = Asker::Claimed("Agent".to_owned());
    Facts::new(
        ConsentKind::AgentCall,
        asker,
        Lasts::Once,
        Effect::Reversible,
    )
}

fn counting(count: &Arc<AtomicUsize>) -> Decide {
    let count = Arc::clone(count);
    Box::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        true
    })
}

#[test]
fn of_two_answers_at_once_one_counts() {
    for _ in 0..200 {
        let register = ConsentRegister::default();
        let answers = Arc::new(AtomicUsize::new(0));
        let _ticket = register.enter("q", facts(), None, counting(&answers));
        let taken: Vec<Decided> = std::thread::scope(|scope| {
            let yes = scope.spawn(|| register.decide("q", true));
            let no = scope.spawn(|| register.decide("q", false));
            vec![yes.join().expect("yes"), no.join().expect("no")]
        });
        assert!(taken.contains(&Decided::Taken), "{taken:?}");
        assert!(taken.contains(&Decided::TooLate), "{taken:?}");
        assert_eq!(answers.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn a_question_ends_with_whoever_asks() {
    let register = ConsentRegister::default();
    let answers = Arc::new(AtomicUsize::new(0));
    let first = register.enter("1", facts(), None, counting(&answers));
    let second = register.enter("2", facts(), None, counting(&answers));
    let ids = |register: &ConsentRegister| -> Vec<String> {
        let questions = register.questions();
        questions.into_iter().map(|question| question.id).collect()
    };
    assert_eq!(ids(&register), ["1", "2"]);
    drop(first);
    assert_eq!(ids(&register), ["2"]);
    assert_eq!(register.decide("1", true), Decided::TooLate);
    assert!(register.is_open());
    drop(second);
    assert!(!register.is_open());
    assert_eq!(answers.load(Ordering::SeqCst), 0);
}

#[test]
fn a_yes_that_does_not_say_enough_leaves_the_question_open() {
    let register = ConsentRegister::default();
    let answers = Arc::new(AtomicUsize::new(0));
    let missing = Some(Missing::Choice);
    let _ticket = register.enter("q", facts(), missing, counting(&answers));
    let needs = Decided::Needs(Missing::Choice);
    assert_eq!(register.decide("q", true), needs);
    assert_eq!(answers.load(Ordering::SeqCst), 0);
    assert_eq!(register.decide("q", false), Decided::Taken);
}

#[test]
fn an_answered_question_asks_for_nothing_more() {
    let register = ConsentRegister::default();
    let missing = Some(Missing::Choice);
    let _ticket = register.enter("q", facts(), missing, Box::new(|_| true));
    assert_eq!(register.decide("q", false), Decided::Taken);
    assert_eq!(register.decide("q", true), Decided::TooLate);
}

#[test]
fn every_change_is_told() {
    let register = ConsentRegister::default();
    let mut changes = register.changes();
    let ticket = register.enter("q", facts(), None, Box::new(|_| true));
    assert!(changes.has_changed().expect("the register lives"));
    assert_eq!(*changes.borrow_and_update(), 1);
    drop(ticket);
    assert!(changes.has_changed().expect("the register lives"));
    assert_eq!(*changes.borrow_and_update(), 0);
}

/// The window takes a question away once, whether it was answered or its asker left.
#[test]
fn the_end_of_a_question_is_told_once() {
    let register = ConsentRegister::default();
    let told = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&told);
    register.on_closed(Arc::new(move |id| {
        log.lock().expect("log").push(id.to_owned());
    }));
    let answers = Arc::new(AtomicUsize::new(0));
    let answered = register.enter("answered", facts(), None, counting(&answers));
    let left = register.enter("left", facts(), None, counting(&answers));
    register.close("answered");
    drop(answered);
    drop(left);
    assert_eq!(*told.lock().expect("log"), ["answered", "left"]);
}
