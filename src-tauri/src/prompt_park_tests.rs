//! Tests for the parked questions (spec 049, T014): one answer per question, timeout, cancel and
//! the missing window.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::{PromptEnd, PromptPark};
use crate::consent::{
    Asker, Consent, ConsentKind, ConsentRegister, Decided, Effect, Facts, Lasts, Parked, Yes,
};

impl Parked<u32> for String {
    fn consent(&self) -> Option<Consent<u32>> {
        let asker = Asker::Claimed(self.clone());
        let facts = Facts::new(
            ConsentKind::AgentCall,
            asker,
            Lasts::Once,
            Effect::Reversible,
        );
        Some(Consent {
            facts,
            yes: Yes::Answer(1),
            no: 0,
        })
    }
}

/// What the emitter saw: the id and the question of each.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

fn park() -> (PromptPark<String, u32>, Seen) {
    let park = PromptPark::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    park.set_emitter(Arc::new(move |id: &str, q: &String| {
        log.lock().expect("log").push((id.to_owned(), q.clone()));
        true
    }));
    (park, seen)
}

#[tokio::test(start_paused = true)]
async fn an_answer_arrives_once() {
    let (park, seen) = park();
    let token = CancellationToken::new();
    let asker = {
        let park = park.clone();
        let token = token.clone();
        tokio::spawn(async move { park.ask(&"allow?".to_owned(), &token, |_| {}).await })
    };
    while seen.lock().expect("log").is_empty() {
        tokio::task::yield_now().await;
    }
    let id = seen.lock().expect("log")[0].0.clone();
    assert!(park.answer(&id, 7));
    assert!(!park.answer(&id, 8), "a second answer is ignored");
    assert_eq!(asker.await.expect("join"), Ok(7));
    assert_eq!(park.waiting(), 0);
}

/// Something whose asker gives up by itself.
struct Hasty;

impl Parked<u32> for Hasty {
    fn consent(&self) -> Option<Consent<u32>> {
        None
    }

    fn asker_gives_up(&self) -> bool {
        true
    }
}

#[tokio::test(start_paused = true)]
async fn only_what_an_asker_gives_up_expires() {
    let token = CancellationToken::new();
    let hasty: PromptPark<Hasty, u32> = PromptPark::with_patience(Duration::from_secs(60));
    hasty.set_emitter(Arc::new(|_: &str, _: &Hasty| true));
    assert_eq!(
        hasty.ask(&Hasty, &token, |_| {}).await,
        Err(PromptEnd::Expired)
    );
    assert_eq!(hasty.waiting(), 0);

    let patient: PromptPark<String, u32> = PromptPark::with_patience(Duration::from_secs(60));
    patient.set_emitter(Arc::new(|_: &str, _: &String| true));
    let question = "q".to_owned();
    let asking = patient.ask(&question, &token, |_| {});
    let a_day = Duration::from_secs(24 * 60 * 60);
    assert!(tokio::time::timeout(a_day, asking).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn the_token_cancels() {
    let (park, _) = park();
    let token = CancellationToken::new();
    let child = token.child_token();
    let asker = {
        let park = park.clone();
        tokio::spawn(async move { park.ask(&"q".to_owned(), &child, |_| {}).await })
    };
    tokio::task::yield_now().await;
    token.cancel();
    assert_eq!(asker.await.expect("join"), Err(PromptEnd::Cancelled));
}

#[tokio::test(start_paused = true)]
async fn cancel_all_ends_every_waiter() {
    let (park, seen) = park();
    let token = CancellationToken::new();
    let mut askers = Vec::new();
    for _ in 0..3 {
        let park = park.clone();
        let token = token.clone();
        askers.push(tokio::spawn(async move {
            park.ask(&"q".to_owned(), &token, |_| {}).await
        }));
    }
    while seen.lock().expect("log").len() < 3 {
        tokio::task::yield_now().await;
    }
    park.cancel_all();
    for asker in askers {
        assert_eq!(asker.await.expect("join"), Err(PromptEnd::Cancelled));
    }
}

#[tokio::test]
async fn without_a_window_nobody_is_asked() {
    let park: PromptPark<String, u32> = PromptPark::new();
    assert!(!park.has_emitter());
    let token = CancellationToken::new();
    assert_eq!(
        park.ask(&"q".to_owned(), &token, |_| {}).await,
        Err(PromptEnd::NoWindow)
    );
    let refusing: PromptPark<String, u32> = PromptPark::new();
    refusing.set_emitter(Arc::new(|_: &str, _: &String| false));
    assert!(refusing.has_emitter());
    assert_eq!(
        refusing.ask(&"q".to_owned(), &token, |_| {}).await,
        Err(PromptEnd::NoWindow)
    );
    assert!(!refusing.answer("unknown", 1));
}

#[tokio::test(start_paused = true)]
async fn on_id_learns_the_id_before_the_question_goes_out() {
    let (park, seen) = park();
    let token = CancellationToken::new();
    let learned = Arc::new(Mutex::new(String::new()));
    let asker = {
        let park = park.clone();
        let learned = Arc::clone(&learned);
        tokio::spawn(async move {
            park.ask(&"q".to_owned(), &token, |id| {
                *learned.lock().expect("id") = id.to_owned();
            })
            .await
        })
    };
    while seen.lock().expect("log").is_empty() {
        tokio::task::yield_now().await;
    }
    let id = seen.lock().expect("log")[0].0.clone();
    assert_eq!(*learned.lock().expect("id"), id);
    park.answer(&id, 1);
    assert_eq!(asker.await.expect("join"), Ok(1));
}

#[tokio::test(start_paused = true)]
async fn a_waiting_question_stands_in_the_register_and_is_decided_there() {
    for (yes, answer) in [(true, 1), (false, 0)] {
        let register = ConsentRegister::default();
        let park = PromptPark::in_register(Duration::from_secs(120), register.clone());
        park.set_emitter(Arc::new(|_: &str, _: &String| true));
        let mut changes = register.changes();
        let asker = {
            let park = park.clone();
            let token = CancellationToken::new();
            tokio::spawn(async move { park.ask(&"q".to_owned(), &token, |_| {}).await })
        };
        changes.changed().await.expect("it is told");
        let id = register.questions()[0].id.clone();
        assert_eq!(register.decide(&id, yes), Decided::Taken);
        assert!(!park.answer(&id, 9), "the window is too late");
        assert_eq!(asker.await.expect("join"), Ok(answer));
        assert!(!register.is_open());
    }
}

/// A connection or a turn that ends drops the future without firing its token.
#[tokio::test(start_paused = true)]
async fn a_question_whose_asker_is_gone_is_closed() {
    let register = ConsentRegister::default();
    let park: PromptPark<String, u32> =
        PromptPark::in_register(Duration::from_secs(120), register.clone());
    park.set_emitter(Arc::new(|_: &str, _: &String| true));
    let token = CancellationToken::new();
    {
        let question = "q".to_owned();
        let asking = park.ask(&question, &token, |_| {});
        let given_up = tokio::time::timeout(Duration::from_secs(1), asking).await;
        assert!(given_up.is_err());
    }
    assert!(!register.is_open());
    assert_eq!(park.waiting(), 0);
}

/// The asker has not resumed yet, but the question is over.
#[tokio::test(start_paused = true)]
async fn an_answer_or_a_cancel_closes_the_question_at_once() {
    for cancel in [false, true] {
        let register = ConsentRegister::default();
        let park = PromptPark::in_register(Duration::from_secs(120), register.clone());
        park.set_emitter(Arc::new(|_: &str, _: &String| true));
        let mut changes = register.changes();
        let asker = {
            let park = park.clone();
            let token = CancellationToken::new();
            tokio::spawn(async move { park.ask(&"q".to_owned(), &token, |_| {}).await })
        };
        changes.changed().await.expect("it is told");
        let id = register.questions()[0].id.clone();
        if cancel {
            park.cancel_all();
        } else {
            assert!(park.answer(&id, 1));
        }
        assert!(!register.is_open());
        assert_eq!(register.decide(&id, true), Decided::TooLate);
        asker.await.expect("join").ok();
    }
}

/// The questions can all end between the register and the window: the close then arrives first.
#[tokio::test]
async fn a_question_ended_before_it_reached_the_window_is_closed_again() {
    let register = ConsentRegister::default();
    let park: PromptPark<String, u32> = PromptPark::in_register(Duration::MAX, register.clone());
    let heard = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&heard);
    register.on_closed(Arc::new(move |_: &str| {
        log.lock().expect("log").push("closed")
    }));
    let (log, ending) = (Arc::clone(&heard), park.clone());
    park.set_emitter(Arc::new(move |_: &str, _: &String| {
        ending.cancel_all();
        log.lock().expect("log").push("asked");
        true
    }));
    let ended = park
        .ask(&"allow?".to_owned(), &CancellationToken::new(), |_| {})
        .await;
    assert_eq!(ended, Err(PromptEnd::Cancelled));
    assert_eq!(*heard.lock().expect("log"), ["closed", "asked", "closed"]);
}
