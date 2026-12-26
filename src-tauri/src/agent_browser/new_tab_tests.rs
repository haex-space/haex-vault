//! Tests for the question before a tab a page opened (spec 065 T053 `newTab`, research R9): Plan
//! refuses it, Auto opens an allowed website without asking and asks for any other, the answer
//! allowing that website once; Manuell always asks; a blocked address never asks.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::json;

use super::cdp::Connection;
use super::error::BrowserError;
use super::executor::BrowserEnv;
use super::prompts::{new_browser_prompts, BrowserPromptKind, BrowserPrompts, BrowserQuestion};
use super::session::{Session, MAX_TABS};
use super::sessions::SessionHooks;
use super::sites::{Site, Verdict};
use super::tab::Paused;
use super::StartConfig;
use crate::caller::Caller;
use crate::chat::tools::permission::PermissionMode;
use crate::mcp_server::grants::{BrowserRights, SiteGrant, SiteLevel};

/// An app whose agent may operate `https://example.org`.
struct Env;

#[async_trait]
impl BrowserEnv for Env {
    async fn rights(&self, _caller: &Caller) -> Option<BrowserRights> {
        Some(BrowserRights {
            user_browser: false,
            sites: [(
                Site::parse("https://example.org").unwrap(),
                SiteGrant {
                    level: SiteLevel::Operate,
                    fill_remembered: false,
                },
            )]
            .into_iter()
            .collect(),
            ..Default::default()
        })
    }

    async fn remember(
        &self,
        _: &Caller,
        _: &Site,
        _: SiteLevel,
        _: Option<&str>,
    ) -> Result<(), String> {
        Ok(())
    }

    async fn agent_name(&self, _caller: &Caller) -> String {
        "Testagent".to_owned()
    }

    fn locale(&self) -> String {
        "en".to_owned()
    }

    async fn start_config(&self) -> Result<StartConfig, BrowserError> {
        std::future::pending().await
    }

    fn downloads_folder(&self) -> Result<std::path::PathBuf, String> {
        Err("no downloads in this test".to_owned())
    }

    async fn file_rights(
        &self,
        _caller: &Caller,
    ) -> Option<(
        crate::files::local::OwnPlaces,
        crate::files::access::AgentGrants,
    )> {
        None
    }

    async fn password_rights(
        &self,
        _caller: &Caller,
    ) -> Option<crate::mcp_server::grants::PasswordRights> {
        None
    }

    fn passwords(&self) -> Option<crate::passwords::service::PasswordsService> {
        None
    }

    async fn remember_request(
        &self,
        _: &Caller,
        _: &Site,
        _: crate::mcp_server::grants::RequestRule,
        _: Option<&str>,
    ) -> Result<(), String> {
        Ok(())
    }

    async fn remember_fill(&self, _: &Caller, _: &Site, _: Option<&str>) -> Result<(), String> {
        Ok(())
    }
}

/// A session in `mode` whose questions are recorded and answered with `allow`.
fn session(mode: PermissionMode, allow: bool) -> (Arc<Session>, Arc<Mutex<Vec<BrowserQuestion>>>) {
    let prompts = new_browser_prompts();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (recording, answering) = (Arc::clone(&asked), prompts.clone());
    prompts.set_emitter(Arc::new(move |id: &str, question: &BrowserQuestion| {
        recording.lock().unwrap().push(question.clone());
        let decision = if allow { "allow" } else { "deny" };
        let answer = serde_json::from_value(json!({ "decision": decision })).unwrap();
        let (answering, id) = (answering.clone(), id.to_owned());
        tokio::spawn(async move {
            answering.answer(&id, answer);
        });
        true
    }));
    (session_asking(mode, prompts), asked)
}

fn session_asking(mode: PermissionMode, prompts: BrowserPrompts) -> Arc<Session> {
    let session = Session::new(
        "s1".to_owned(),
        Caller::ExternalAgent {
            id: "a1".to_owned(),
        },
        Arc::new(Env),
        prompts,
        Arc::new(|_| {}),
        SessionHooks {
            stop: Arc::new(|| {}),
            changed: Arc::new(|| {}),
            gone: Arc::new(|| {}),
        },
    );
    session.set_mode(mode);
    session
}

#[tokio::test]
async fn a_browser_action_can_wait_for_opened_tabs_to_finish() {
    let (session, _) = session(PermissionMode::Auto, true);
    session.opened_tab_started();
    let waiting = {
        let session = Arc::clone(&session);
        tokio::spawn(async move {
            session
                .wait_for_opened_tabs(&tokio_util::sync::CancellationToken::new())
                .await
        })
    };

    tokio::task::yield_now().await;
    assert!(!waiting.is_finished());
    session.opened_tab_finished();
    tokio::time::timeout(std::time::Duration::from_secs(1), waiting)
        .await
        .expect("the popup completion wakes the action")
        .expect("the waiter runs");
}

fn kinds(asked: &Mutex<Vec<BrowserQuestion>>) -> Vec<(BrowserPromptKind, Option<String>)> {
    asked
        .lock()
        .unwrap()
        .iter()
        .map(|question| (question.kind, question.site.clone()))
        .collect()
}

#[tokio::test]
async fn concurrent_new_tabs_cannot_reserve_more_than_the_limit() {
    let (session, _) = session(PermissionMode::Auto, true);
    let (from_browser, _browser_writes) = std::io::pipe().unwrap();
    let (_browser_reads, to_browser) = std::io::pipe().unwrap();
    let connection = Arc::new(Connection::new(from_browser, to_browser));
    let opening = session.tabs_of(&connection).await;
    // A tool call reserves before CDP returns its target; popups can arrive during that await.
    let explicit = session.reserve_new_tab(None).unwrap();
    let reservations = (0..MAX_TABS + 4)
        .map(|n| {
            let session = Arc::clone(&session);
            tokio::task::spawn_blocking(move || {
                session.reserve_new_tab(Some(&format!("target-{n}")))
            })
        })
        .collect::<Vec<_>>();
    let mut ids = vec![explicit.clone()];
    for reservation in reservations {
        if let Some(id) = reservation.await.unwrap() {
            ids.push(id);
        }
    }

    assert_eq!(ids.len(), MAX_TABS);
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), MAX_TABS);
    assert!(session.reserve_new_tab(Some("one-too-many")).is_none());
    assert!(session.reserve_new_tab(None).is_none());

    // Registering the real target replaces its pending slot, without freeing a place for a popup.
    let hooks = session.tab_hooks(&explicit).await;
    (hooks.on_target)("explicit-target");
    assert_eq!(
        session.tab_of_target("explicit-target"),
        Some(explicit.clone())
    );
    assert!(session.reserve_new_tab(Some("still-too-many")).is_none());
    assert!(session.reserve_new_tab(None).is_none());
    drop(opening);

    // Both failed setup and an ordinary close release the same reservation.
    session.forget_targets(&explicit);
    let pending = session.reserve_new_tab(None).unwrap();
    session.forget_targets(&pending);

    // Cancellation drops the tab lock before the target is registered. The next call reclaims
    // only that pending slot, keeping every popup that is still being adopted.
    let cancelled = session.tabs_of(&connection).await;
    assert!(session.reserve_new_tab(None).is_some());
    drop(cancelled);
    drop(session.tabs_of(&connection).await);
    assert!(session.reserve_new_tab(Some("replacement-popup")).is_some());
    assert!(session.reserve_new_tab(Some("still-over-limit")).is_none());
}

#[tokio::test]
async fn a_new_tab_consumes_only_its_opener_submit_grant_after_disarm() {
    let (session, asked) = session(PermissionMode::Auto, false);
    let paused = Paused {
        url: "https://example.org/submit".to_owned(),
        method: "POST".to_owned(),
        document: true,
        main: true,
        body: Some("email=a%40b.de".to_owned()),
        has_body: true,
    };

    session.arm("t1");
    let first = session.reserve_submit_for_new_tab("t1").unwrap();
    session.disarm();
    session.arm("t1");
    let second = session.reserve_submit_for_new_tab("t1").unwrap();
    session.disarm();

    assert_eq!(
        session.check_send("t1", &paused).await,
        Verdict::Refuse("user_declined")
    );
    assert_eq!(
        session.check_new_tab_send(Some(first), &paused).await,
        Verdict::Go
    );
    session.finish_pending_new_tab(Some(first));
    assert_eq!(
        session.check_new_tab_send(Some(second), &paused).await,
        Verdict::Go
    );
    session.finish_pending_new_tab(Some(second));
    assert_eq!(
        session.check_new_tab_send(Some(second), &paused).await,
        Verdict::Refuse("user_declined")
    );
    assert_eq!(kinds(&asked).len(), 2);
}

#[tokio::test]
async fn plan_refuses_a_new_tab_without_asking() {
    let (session, asked) = session(PermissionMode::Plan, true);
    assert_eq!(
        session.check_new_tab("https://example.org/a").await,
        Verdict::Refuse("plan_mode")
    );
    assert!(kinds(&asked).is_empty());
}

#[tokio::test]
async fn auto_opens_an_allowed_website_without_asking() {
    let (session, asked) = session(PermissionMode::Auto, false);
    assert_eq!(
        session.check_new_tab("https://example.org/a").await,
        Verdict::Go
    );
    assert!(kinds(&asked).is_empty());
}

#[tokio::test]
async fn auto_asks_for_another_website_and_the_answer_allows_it_once() {
    let (session, asked) = session(PermissionMode::Auto, true);
    assert_eq!(
        session.check_new_tab("https://partner.example/x").await,
        Verdict::Go
    );
    assert_eq!(
        kinds(&asked),
        [(
            BrowserPromptKind::NewTab,
            Some("https://partner.example".to_owned())
        )]
    );
    assert!(session
        .once_allowed_sites()
        .contains(&Site::parse("https://partner.example").unwrap()));
    // One answer: the website now loads in this session without a second question.
    assert_eq!(
        session.check_new_tab("https://partner.example/y").await,
        Verdict::Go
    );
    assert_eq!(
        session.check("https://partner.example/z").await,
        Verdict::Go
    );
    assert_eq!(kinds(&asked).len(), 1);
}

#[tokio::test]
async fn a_declined_new_tab_allows_nothing() {
    let (session, asked) = session(PermissionMode::Auto, false);
    assert_eq!(
        session.check_new_tab("https://partner.example/x").await,
        Verdict::Refuse("user_declined")
    );
    assert_eq!(kinds(&asked).len(), 1);
    assert!(session.once_allowed_sites().is_empty());
}

#[tokio::test]
async fn manual_asks_even_for_an_allowed_website() {
    let (session, asked) = session(PermissionMode::Manual, false);
    assert_eq!(
        session.check_new_tab("https://example.org/a").await,
        Verdict::Refuse("user_declined")
    );
    assert_eq!(
        kinds(&asked),
        [(
            BrowserPromptKind::NewTab,
            Some("https://example.org".to_owned())
        )]
    );
}

#[tokio::test]
async fn a_blocked_address_is_refused_without_asking() {
    let (session, asked) = session(PermissionMode::Manual, true);
    assert_eq!(
        session.check_new_tab("file:///etc/passwd").await,
        Verdict::Refuse("blocked_address")
    );
    assert!(kinds(&asked).is_empty());
}

fn post(url: &str, body: Option<&str>) -> Paused {
    Paused {
        url: url.to_owned(),
        method: "POST".to_owned(),
        document: false,
        main: true,
        body: body.map(str::to_owned),
        has_body: body.is_some(),
    }
}

/// Spec 065 FR-011 (amended 2026-11-08): a request that changes something but sends nothing
/// personal goes without a question; one with personal data asks; Plan refuses both.
#[tokio::test]
async fn a_request_asks_only_when_it_sends_personal_data() {
    let (session, asked) = session(PermissionMode::Auto, false);
    let search = post("https://example.org/search", Some("q=mobland"));
    assert_eq!(session.check_send("t1", &search).await, Verdict::Go);
    assert!(kinds(&asked).is_empty(), "a search is not asked about");

    let registration = post("https://example.org/api", Some("email=a%40b.de&password=x"));
    assert_eq!(
        session.check_send("t1", &registration).await,
        Verdict::Refuse("user_declined")
    );
    assert_eq!(kinds(&asked).len(), 1);
    assert_eq!(kinds(&asked)[0].0, BrowserPromptKind::Request);

    let (plan, asked) = self::session(PermissionMode::Plan, false);
    assert_eq!(
        plan.check_send("t1", &search).await,
        Verdict::Refuse("plan_mode")
    );
    assert!(kinds(&asked).is_empty());
}

/// The allowance of an approved action is for the request that needed one: a harmless request
/// that goes first leaves it for the one that carries personal data.
#[tokio::test]
async fn a_harmless_request_does_not_use_up_the_allowance_of_an_action() {
    let (session, asked) = session(PermissionMode::Auto, false);
    session.arm("t1");

    let harmless = post("https://example.org/track", Some(r#"{"events":[]}"#));
    assert_eq!(session.check_send("t1", &harmless).await, Verdict::Go);
    let personal = post("https://example.org/api", Some("email=a%40b.de"));
    assert_eq!(session.check_send("t1", &personal).await, Verdict::Go);

    assert!(kinds(&asked).is_empty(), "the allowance covered it");
}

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

    let call = session.call_starts();
    let waiting = ask();
    asked.recv().await.expect("asked");
    assert!(session.questions_open());
    drop(call);
    assert_eq!(waiting.await.unwrap(), Verdict::Refuse("stopped"));
    assert!(!session.questions_open());
    assert_eq!(ask().await.unwrap(), Verdict::Refuse("stopped"));
    assert!(asked.try_recv().is_err(), "nothing was asked");

    // After a call that finished, a page asks for as long as the session lives.
    session.call_starts().finish();
    let waiting = ask();
    asked.recv().await.expect("asked again");
    session.cancel.cancel();
    assert_eq!(waiting.await.unwrap(), Verdict::Refuse("stopped"));
}
