//! Tests for the end of the questions a page set off (spec 126 FR-032): with the call that operates
//! the pages, with no other one, and not for the user who gives a tab back.

use tokio_util::sync::CancellationToken;

use super::*;

/// Spec 126 FR-032: a question a page set off ends with the agent's call, also when the call is
/// dropped halfway, and a stopped agent's pages ask nothing until its next call.
#[tokio::test]
async fn a_page_question_ends_when_the_agent_is_stopped() {
    let prompts = new_browser_prompts();
    let (tell, mut asked) = tokio::sync::mpsc::unbounded_channel();
    prompts.set_emitter(Arc::new(move |_: &str, _: &BrowserQuestion| {
        tell.send(()).is_ok()
    }));
    let session = session_asking(PermissionMode::Auto, prompts);
    let personal = post("https://example.org/api", Some("email=a%40b.de&password=x"));
    let ask = || {
        let (session, personal) = (Arc::clone(&session), personal.clone());
        tokio::spawn(async move { session.check_send("t1", &personal).await })
    };

    let live = CancellationToken::new();
    let call = session.call_starts();
    call.operates(&live).expect("runs");
    let waiting = ask();
    asked.recv().await.expect("asked");
    assert!(session.questions_open());
    drop(call);
    assert_eq!(waiting.await.unwrap(), Verdict::Refuse("stopped"));
    assert!(!session.questions_open());
    assert_eq!(ask().await.unwrap(), Verdict::Refuse("stopped"));
    assert!(asked.try_recv().is_err(), "nothing was asked");

    // After a call that finished, a page asks for as long as the session lives.
    let call = session.call_starts();
    call.operates(&live).expect("runs");
    call.finish();
    let waiting = ask();
    asked.recv().await.expect("asked again");
    session.cancel.cancel();
    assert_eq!(waiting.await.unwrap(), Verdict::Refuse("stopped"));
}

/// A session in Auto whose questions reach the returned channel by id.
fn session_heard() -> (
    Arc<Session>,
    BrowserPrompts,
    tokio::sync::mpsc::UnboundedReceiver<String>,
) {
    let prompts = new_browser_prompts();
    let (tell, asked) = tokio::sync::mpsc::unbounded_channel();
    prompts.set_emitter(Arc::new(move |id: &str, _: &BrowserQuestion| {
        tell.send(id.to_owned()).is_ok()
    }));
    let session = session_asking(PermissionMode::Auto, prompts.clone());
    (session, prompts, asked)
}

/// Calls of one agent overlap: a cancelled one ends the page questions only while it operates the
/// pages, and one that never got them has no say.
#[tokio::test]
async fn a_cancelled_call_leaves_the_pages_of_another_alone() {
    let (session, _prompts, mut asked) = session_heard();
    let personal = post("https://example.org/api", Some("email=a%40b.de&password=x"));
    let live = CancellationToken::new();
    let first = session.call_starts();
    first.operates(&live).expect("runs");
    let queued = session.call_starts();
    let waiting = tokio::spawn({
        let (session, personal) = (Arc::clone(&session), personal.clone());
        async move { session.check_send("t1", &personal).await }
    });
    asked.recv().await.expect("asked");

    drop(queued);
    tokio::task::yield_now().await;
    assert!(session.questions_open(), "the queued call had no pages");

    // The next call takes the pages before the old question is polled again: it ends all the same.
    let next = session.call_starts();
    drop(first);
    next.operates(&live).expect("runs");
    assert_eq!(waiting.await.unwrap(), Verdict::Refuse("stopped"));

    // A call cancelled while it waited for the tabs does not run, and asks nothing.
    let late = session.call_starts();
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(late.operates(&cancelled).is_err());
    assert_eq!(
        session.check_send("t1", &personal).await,
        Verdict::Refuse("stopped")
    );
    assert!(asked.try_recv().is_err(), "nothing was asked");
}

/// The user took over a running call and gives a tab back: they are asked about its website,
/// though no call of the agent waits.
#[tokio::test]
async fn giving_back_asks_about_a_website_after_a_halted_call() {
    let (session, _prompts, mut asked) = session_heard();
    let url = "https://partner.example/z";
    let call = session.call_starts();
    call.operates(&CancellationToken::new()).expect("runs");
    drop(call);
    assert_eq!(
        session.check(url).await,
        Verdict::Refuse("site_not_allowed")
    );
    assert!(asked.try_recv().is_err(), "a page asks nothing now");

    let returning = tokio::spawn({
        let session = Arc::clone(&session);
        async move { session.check_for_user(url).await }
    });
    asked.recv().await.expect("the user is asked");
    session.cancel.cancel();
    assert_eq!(
        returning.await.unwrap(),
        Verdict::Refuse("site_not_allowed")
    );
}

/// A closed tab drops the question its page set off; no later action waits for it.
#[tokio::test]
async fn a_question_of_a_closed_tab_is_not_open_any_more() {
    let (session, _prompts, mut asked) = session_heard();
    let personal = post("https://example.org/api", Some("email=a%40b.de&password=x"));
    let watching = tokio::spawn({
        let session = Arc::clone(&session);
        async move { session.check_send("t1", &personal).await }
    });
    asked.recv().await.expect("asked");
    assert!(session.questions_open());
    watching.abort();
    assert!(watching.await.expect_err("aborted").is_cancelled());
    assert!(!session.questions_open());
}

/// What a page is refused after its call ended must not count against the next call of the tab.
#[tokio::test]
async fn a_page_refused_after_its_call_ended_fails_no_tool() {
    let (session, _prompts, mut asked) = session_heard();
    let personal = post("https://example.org/api", Some("email=a%40b.de&password=x"));
    let call = session.call_starts();
    call.operates(&CancellationToken::new()).expect("runs");
    let waiting = tokio::spawn({
        let (session, personal) = (Arc::clone(&session), personal.clone());
        async move { session.check_request("t1", personal).await }
    });
    asked.recv().await.expect("asked");
    drop(call);
    assert_eq!(waiting.await.unwrap(), Verdict::Refuse("abandoned"));
}
