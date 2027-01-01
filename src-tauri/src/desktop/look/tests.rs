//! Seeing the screen, on the library's stand-in: no real screen is ever asked.

use crate::agent_profiles::Subject;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use haex_desktop_control::stand_in::StandIn;
use haex_desktop_control::SessionOptions;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::executor::{LookEnv, LookTools, Reader, LOOK, SESSION_END, SESSION_START};
use super::session::Sessions;
use crate::caller::Caller;
use crate::chat::tools::native_action::{NativeCall, NativeError, NativeExecutor, NativeReply};
use crate::chat::tools::permission::PermissionMode;
use crate::consent::ConsentRegister;
use crate::desktop::control::{DesktopPrompts, Running};
use crate::locks::lock_or_recover;
use crate::mcp_server::grants::{DesktopLevel, Rights};

#[derive(Clone)]
struct Fake {
    rights: Arc<Mutex<Rights>>,
    reader: Arc<Mutex<Reader>>,
    turn: Arc<Mutex<String>>,
    /// Runs when the reader is asked for the given number of times.
    meanwhile: Arc<Mutex<Option<(u32, Meanwhile)>>>,
}

type Meanwhile = Box<dyn FnOnce() + Send>;

#[async_trait]
impl LookEnv for Fake {
    async fn rights(&self) -> Rights {
        lock_or_recover(&self.rights).clone()
    }

    fn reader(&self) -> Reader {
        let due = {
            let mut meanwhile = lock_or_recover(&self.meanwhile);
            match meanwhile.as_mut() {
                Some((calls, _)) if *calls > 1 => {
                    *calls -= 1;
                    None
                }
                _ => meanwhile.take(),
            }
        };
        if let Some((_, happen)) = due {
            happen();
        }
        lock_or_recover(&self.reader).clone()
    }

    fn turn(&self) -> String {
        lock_or_recover(&self.turn).clone()
    }

    async fn provider_name(&self, _: &Reader) -> String {
        String::new()
    }
}

struct Rig {
    tools: LookTools<Fake>,
    env: Fake,
    screen: StandIn,
    asked: Arc<Mutex<Vec<String>>>,
    register: ConsentRegister,
    _lock: tempfile::TempDir,
}

/// A device whose user answers the start question with `yes`.
fn rig(level: DesktopLevel, yes: bool) -> Rig {
    let lock = tempfile::tempdir().expect("temp dir");
    let screen = StandIn::new();
    let directory = lock.path().to_owned();
    let sessions = Sessions::new(
        Arc::new(screen.clone()),
        Box::new(move || SessionOptions::in_directory(directory.clone())),
        Arc::new(|_| {}),
    );
    let register = ConsentRegister::default();
    let prompts = DesktopPrompts::in_register(std::time::Duration::MAX, register.clone());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (park, seen) = (prompts.clone(), asked.clone());
    prompts.set_emitter(Arc::new(move |id, question| {
        lock_or_recover(&seen).push(question.model.clone());
        let (park, id) = (park.clone(), id.to_owned());
        tokio::spawn(async move { park.answer(&id, yes) });
        true
    }));
    let env = Fake {
        rights: Arc::new(Mutex::new(Rights {
            desktop: level,
            ..Rights::default()
        })),
        reader: Arc::new(Mutex::new(Reader {
            model: "eyes".into(),
            cloud: false,
            provider: None,
            subject: Some(Subject::Model("eyes".into())),
        })),
        turn: Arc::new(Mutex::new("turn-1".into())),
        meanwhile: Default::default(),
    };
    let tools = LookTools {
        env: env.clone(),
        sessions,
        prompts,
        register: register.clone(),
        agreed: Default::default(),
        shown_in: Default::default(),
    };
    Rig {
        tools,
        env,
        screen,
        asked,
        register,
        _lock: lock,
    }
}

impl Rig {
    async fn call(&self, action: &str, input: Value) -> Result<NativeReply, NativeError> {
        let call = NativeCall::builtin(PermissionMode::Auto);
        self.tools
            .run(action, input, &call, &CancellationToken::new())
            .await
    }

    /// Starts a session; the window covers at once what it hides.
    async fn start(&self) -> Result<NativeReply, NativeError> {
        let started = self.start_uncovered().await;
        self.tools.sessions.covered(false);
        started
    }

    async fn start_uncovered(&self) -> Result<NativeReply, NativeError> {
        self.call(SESSION_START, json!({ "purpose": "look" })).await
    }

    fn asked(&self) -> usize {
        lock_or_recover(&self.asked).len()
    }
}

fn code(result: Result<NativeReply, NativeError>) -> String {
    result.expect_err("a refusal").code
}

#[tokio::test]
async fn a_yes_shows_the_screen_and_nothing_is_ever_sent_to_it() {
    let rig = rig(DesktopLevel::Operate, true);
    assert_eq!(code(rig.call(LOOK, json!({})).await), "no_session");

    rig.start().await.expect("started");
    rig.start().await.expect("still the same session");
    assert_eq!(rig.asked(), 1);

    let seen = rig.call(LOOK, json!({})).await.expect("a picture");
    assert_eq!(seen.images.len(), 1);
    assert_eq!(seen.images[0].media_type, "image/png");
    assert!(seen.result.get("untrusted_screen_content").is_some());
    let again = rig.call(LOOK, json!({})).await.expect("an answer");
    assert_eq!(again.result["unchanged"], true);
    assert!(again.images.is_empty());

    rig.call(SESSION_END, json!({})).await.expect("ended");
    assert_eq!(code(rig.call(LOOK, json!({})).await), "no_session");
    assert!(rig.screen.inputs().is_empty());
}

#[tokio::test]
async fn without_the_right_nobody_is_asked() {
    let rig = rig(DesktopLevel::Off, true);
    assert_eq!(code(rig.start().await), "not_allowed");
    assert_eq!(rig.asked(), 0);
}

#[tokio::test]
async fn a_no_starts_no_session() {
    let rig = rig(DesktopLevel::Look, false);
    assert_eq!(code(rig.start().await), "user_declined");
    assert!(rig.tools.sessions.view().is_none());
}

#[tokio::test]
async fn a_right_taken_away_ends_the_session() {
    let rig = rig(DesktopLevel::Look, true);
    rig.start().await.expect("started");
    lock_or_recover(&rig.env.rights).desktop = DesktopLevel::Off;
    assert_eq!(code(rig.call(LOOK, json!({})).await), "not_allowed");
    assert!(rig.tools.sessions.view().is_none());
}

#[tokio::test]
async fn another_model_needs_a_new_yes() {
    let rig = rig(DesktopLevel::Look, true);
    rig.start().await.expect("started");
    lock_or_recover(&rig.env.reader).cloud = true;
    assert_eq!(code(rig.call(LOOK, json!({})).await), "no_session");
    rig.start().await.expect("asked again");
    assert_eq!(rig.asked(), 2);
}

#[tokio::test]
async fn an_open_question_does_not_stop_the_look() {
    let rig = rig(DesktopLevel::Look, true);
    rig.start().await.expect("started");
    let _open = rig.register.enter(
        "other",
        crate::consent::Facts::new(
            crate::consent::ConsentKind::AgentCall,
            crate::consent::Asker::Agent("builtin".into()),
            crate::consent::Lasts::Once,
            crate::consent::Effect::Reversible,
        ),
        None,
        Box::new(|_| true),
    );
    let seen = rig.call(LOOK, json!({})).await.expect("a picture");
    assert_eq!(seen.images.len(), 1);
}

#[tokio::test]
async fn a_question_about_passwords_is_not_shown_to_a_profile_without_their_right() {
    use crate::consent::{Asker, ConsentKind, Effect, Facts, Lasts};
    let rig = rig(DesktopLevel::Look, true);
    rig.start().await.expect("started");
    tokio::time::pause();
    for (kind, action) in [
        (ConsentKind::BrowserEntryFill, None),
        (ConsentKind::ToolCall, Some("passwords_entry_create")),
        (ConsentKind::ExtensionConfirm, None),
    ] {
        let mut facts = Facts::new(
            kind,
            Asker::Agent("other".into()),
            Lasts::Once,
            Effect::Reversible,
        );
        facts.action = action.map(str::to_owned);
        let open = rig
            .register
            .enter("passwords", facts, None, Box::new(|_| true));
        assert_eq!(code(rig.call(LOOK, json!({})).await), "passwords_open");
        drop(open);
        // The window may still show it.
        assert_eq!(code(rig.call(LOOK, json!({})).await), "passwords_open");
        tokio::time::advance(crate::consent::PASSWORDS_LINGER).await;
    }
    let shown = rig.register.shows_passwords();
    assert_eq!(code(rig.call(LOOK, json!({})).await), "passwords_open");
    drop(shown);
    assert_eq!(code(rig.call(LOOK, json!({})).await), "passwords_open");
    tokio::time::advance(crate::consent::PASSWORDS_LINGER).await;
    rig.call(LOOK, json!({ "always": true }))
        .await
        .expect("a picture once it is answered");
}

#[tokio::test]
async fn the_users_stop_ends_it_and_passwords_stay_covered_without_their_right() {
    let rig = rig(DesktopLevel::Look, true);
    rig.start().await.expect("started");
    let view = rig.tools.sessions.view().expect("running");
    assert!(view.hides_passwords && !view.paused);
    // A change of rights is judged for the model the session was started with.
    assert_eq!(
        rig.tools.sessions.subject(),
        Some(Subject::Model("eyes".into()))
    );
    Running::stop(&rig.tools.sessions);
    assert!(rig.tools.sessions.view().is_none());
    assert_eq!(code(rig.call(LOOK, json!({})).await), "no_session");
}

#[tokio::test]
async fn an_external_agent_is_refused() {
    let rig = rig(DesktopLevel::Operate, true);
    let call = NativeCall {
        caller: Caller::ExternalAgent { id: "x".into() },
        mode: PermissionMode::Auto,
    };
    let refused = rig
        .tools
        .run(LOOK, json!({}), &call, &CancellationToken::new())
        .await;
    assert_eq!(code(refused), "forbidden_for_agents");
}

#[tokio::test(start_paused = true)]
async fn no_picture_is_taken_before_the_window_covers_the_passwords() {
    let rig = rig(DesktopLevel::Look, true);
    rig.start_uncovered().await.expect("started");
    assert_eq!(code(rig.call(LOOK, json!({})).await), "cover_not_ready");
    rig.tools.sessions.covered(false);
    assert!(!rig
        .call(LOOK, json!({}))
        .await
        .expect("look")
        .images
        .is_empty());
}

#[tokio::test]
async fn every_turn_gets_a_picture_first_and_the_provider_is_part_of_the_yes() {
    let rig = rig(DesktopLevel::Look, true);
    rig.start().await.expect("started");
    assert!(!rig
        .call(LOOK, json!({}))
        .await
        .expect("look")
        .images
        .is_empty());
    assert!(rig
        .call(LOOK, json!({}))
        .await
        .expect("look")
        .images
        .is_empty());
    *lock_or_recover(&rig.env.turn) = "turn-2".into();
    assert!(!rig
        .call(LOOK, json!({}))
        .await
        .expect("look")
        .images
        .is_empty());
    lock_or_recover(&rig.env.reader).provider = Some(uuid::Uuid::new_v4());
    assert_eq!(code(rig.call(LOOK, json!({})).await), "no_session");
}

#[tokio::test]
async fn a_revoked_right_ends_the_running_session() {
    let rig = rig(DesktopLevel::Look, true);
    rig.start().await.expect("started");
    let of = Subject::Model("eyes".into());
    rig.tools
        .sessions
        .rights_changed(Some(&of), &Rights::default());
    assert!(rig.tools.sessions.screens().is_none());
}

#[tokio::test]
async fn nothing_is_shown_while_a_tab_of_a_covered_app_is_open() {
    let rig = rig(DesktopLevel::Look, true);
    rig.start().await.expect("started");
    rig.tools.sessions.covered(true);
    assert_eq!(code(rig.call(LOOK, json!({})).await), "passwords_open");
    rig.tools.sessions.covered(false);
    assert!(!rig
        .call(LOOK, json!({}))
        .await
        .expect("look")
        .images
        .is_empty());
}

#[tokio::test]
async fn rights_read_for_an_ended_session_leave_the_next_one_running() {
    let rig = rig(DesktopLevel::Look, true);
    rig.start().await.expect("started");
    let other = Subject::Model("another".into());
    rig.tools
        .sessions
        .rights_changed(Some(&other), &Rights::default());
    assert!(rig.tools.sessions.screens().is_some());
}

#[tokio::test]
async fn a_tab_opened_and_closed_while_the_picture_is_taken_withholds_it() {
    let rig = rig(DesktopLevel::Look, true);
    rig.start().await.expect("started");
    let sessions = rig.tools.sessions.clone();
    // A look asks who reads before it takes the picture and again afterwards.
    *lock_or_recover(&rig.env.meanwhile) = Some((
        2,
        Box::new(move || {
            sessions.covered(true);
            sessions.covered(false);
        }),
    ));
    assert_eq!(code(rig.call(LOOK, json!({})).await), "passwords_open");
}
