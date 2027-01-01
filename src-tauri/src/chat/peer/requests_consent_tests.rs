//! A message request in the consent register (spec 126 T020).

use super::*;
use crate::chat::peer::request_consent::MessageRequests;
use crate::consent::{self, Decided, Missing, OpenQuestion};

fn question(thread: uuid::Uuid) -> Option<OpenQuestion> {
    let id = format!("message-request:{thread}");
    consent::register()
        .questions()
        .into_iter()
        .find(|open| open.id == id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_is_a_question_and_a_no_declines_it() {
    let (_relay, url) = mock_relay().await;
    let anna = ChatDevice::genesis(std::slice::from_ref(&url));
    let ben = ChatDevice::genesis(&[url]);
    knock(&anna, &ben);
    let thread = anna.thread_with(&ben);
    let requests = MessageRequests::new(anna.db.clone(), Arc::new(|| {}));
    let follower = Arc::clone(&requests);
    let (changes, receiver) = broadcast::channel(4);
    let token = CancellationToken::new();
    let following = tokio::spawn(follower.follow(receiver, token.clone()));
    eventually("the question", || question(thread).is_some()).await;
    let id = question(thread).expect("open").id;

    assert_eq!(
        consent::register().decide(&id, true),
        Decided::Needs(Missing::Choice)
    );
    assert_eq!(consent::register().decide(&id, false), Decided::Taken);
    eventually("the request to go", || list(&anna, true).is_empty()).await;

    let vault = ben.member.vault;
    let blocked = anna
        .db
        .read_blocking(move |r| Ok(received::is_blocked(r, &vault)?))
        .expect("blocked");
    assert!(blocked);
    drop(changes);
    token.cancel();
    following.await.expect("follower");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_answered_in_the_window_closes_the_question() {
    let (_relay, url) = mock_relay().await;
    let anna = ChatDevice::genesis(std::slice::from_ref(&url));
    let ben = ChatDevice::genesis(&[url]);
    knock(&anna, &ben);
    let thread = anna.thread_with(&ben);
    let requests = MessageRequests::new(anna.db.clone(), Arc::new(|| {}));
    requests.reconcile();
    assert!(question(thread).is_some());

    anna.db
        .write_blocking(move |tx| Ok(requests::answer(tx, thread, Answer::Decline, now_ms())?))
        .expect("decline");
    requests.reconcile();

    assert!(question(thread).is_none());
}
