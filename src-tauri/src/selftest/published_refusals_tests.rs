//! Tests of T014 (spec 111 SC-004): in the published test vault every entry point that syncs, links
//! a device, shares or talks to a contact refuses with its reason, and nothing starts that could open
//! a connection.
//! A vault that is not the published one is not refused by the flag, so the flag is what decides.

use std::sync::Arc;

use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::{AppHandle, Manager};

use crate::chat::peer::commands::messages::session;
use crate::chat::peer::commands::requests::{chat_request_answer, AnswerArgs};
use crate::chat::peer::commands::settings::{chat_blossom_check, BlossomCheckArgs};
use crate::chat::peer::requests::Answer;
use crate::chat::peer::session::PeerRegistry;
use crate::error::HaexError;
use crate::state::AppState;
use crate::sync::commands::{
    admission_decide, device_remove, link_code_create, link_confirm, sync_servers_set,
    AdmissionDecideArgs, DeviceRemoveArgs, LinkConfirmArgs, SyncServers,
};
use crate::sync::registry::SyncRegistry;
use crate::vault_gate::VaultGate;

fn app(published: bool) -> AppHandle<MockRuntime> {
    let app = mock_builder()
        .manage(AppState::new(VaultGate::new()))
        .manage(Arc::new(SyncRegistry::default()))
        .build(mock_context(noop_assets()))
        .expect("mock app")
        .handle()
        .clone();
    app.state::<AppState>().set_published_test_vault(published);
    app
}

fn refused<T>(result: Result<T, HaexError>) -> bool {
    matches!(result, Err(HaexError::PublishedTestVault))
}

#[test]
fn an_unclassified_vault_stays_restricted_until_the_fingerprint_check_finishes() {
    let state = AppState::new(VaultGate::new());
    assert!(state.published_vault_is_restricted());
    assert!(refused(state.ensure_not_published_test_vault()));

    state.set_published_test_vault(false);
    assert!(!state.published_vault_is_restricted());
    assert!(state.ensure_not_published_test_vault().is_ok());
}

const DEVICE: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[tokio::test]
async fn a_link_code_is_not_shown() {
    let app = app(true);
    assert!(refused(
        link_code_create(app.state(), app.state()).await.map(|_| ())
    ));
}

#[tokio::test]
async fn a_new_device_is_not_confirmed() {
    let app = app(true);
    let args = LinkConfirmArgs {
        as_main_device: false,
    };
    assert!(refused(link_confirm(app.state(), app.state(), args).await));
}

#[tokio::test]
async fn a_device_is_not_removed() {
    let app = app(true);
    let args = DeviceRemoveArgs {
        device_pubkey: DEVICE.into(),
    };
    assert!(refused(device_remove(app.state(), app.state(), args).await));
}

#[tokio::test]
async fn a_request_to_join_is_not_decided() {
    let app = app(true);
    let args = AdmissionDecideArgs {
        device_pubkey: DEVICE.into(),
        admit: true,
    };
    assert!(refused(
        admission_decide(app.state(), app.state(), args).await
    ));
}

#[tokio::test]
async fn the_server_lists_are_not_stored() {
    let app = app(true);
    let args = SyncServers {
        nostr_relays: Vec::new(),
        iroh_relays: Vec::new(),
        disabled: Vec::new(),
    };
    assert!(refused(
        sync_servers_set(app.state(), app.state(), args).await
    ));
}

#[tokio::test]
async fn the_sync_service_does_not_start_and_binds_nothing() {
    let app = app(true);
    crate::sync::start_for_active_instance(&app, &app.state::<AppState>()).await;
    // The service publishes its registry when it starts; here it is the one the test managed, and
    // no runtime was put into it.
    assert!(app.state::<Arc<SyncRegistry>>().get().is_none());
}

/// The device keys of the published vault are public, so its chat never opens a Nostr connection
/// with them: the delivery does not start, and no chat session exists for a command to find.
#[tokio::test]
async fn the_chat_delivery_does_not_start_and_leaves_no_session() {
    let app = app(true);
    crate::chat::peer::service::start_for_active_instance(&app, &app.state::<AppState>());
    assert!(
        app.try_state::<Arc<PeerRegistry>>().is_none(),
        "the chat service started something"
    );
}

/// Every chat command that sends, answers, downloads or reads through the delivery asks for the
/// session first, and the session is refused with the reason, not with a missing session.
#[tokio::test]
async fn the_chat_session_is_refused_with_the_reason() {
    let app = app(true);
    assert!(refused(session(&app).map(|_| ())));
    // Even a session that exists is not handed out (the flag decides before the registry).
    app.manage(Arc::new(PeerRegistry::default()));
    assert!(refused(session(&app).map(|_| ())));
}

#[tokio::test]
async fn a_request_is_not_answered() {
    let app = app(true);
    let args = AnswerArgs {
        thread_id: "00000000-0000-0000-0000-000000000000".into(),
        answer: Answer::Decline,
    };
    assert!(refused(
        chat_request_answer(app.clone(), app.state(), args).await
    ));
}

#[tokio::test]
async fn a_blossom_server_is_not_asked() {
    let app = app(true);
    let args = BlossomCheckArgs {
        url: "https://blossom.invalid".into(),
    };
    assert!(refused(
        chat_blossom_check(app.state(), args).await.map(|_| ())
    ));
}

/// The flag decides: the same commands, in a vault that is not the published one, are not refused
/// for it (they stop at what they need next, a running service).
#[tokio::test]
async fn an_ordinary_vault_is_not_refused_by_the_flag() {
    let app = app(false);
    let result = link_code_create(app.state(), app.state()).await;
    assert!(!refused(result.map(|_| ())));
}

/// File shares have a shared writer used by both window and agent actions, and the start of the
/// file rules takes the real window system's handle. Check that the session flag reaches the common
/// writer before it opens a source or writes a row.
#[test]
fn the_entry_points_that_cannot_be_called_here_ask_the_flag_first() {
    let command = include_str!("../files/share/commands.rs");
    let save = command
        .split("pub async fn file_share_save(")
        .nth(1)
        .expect("file_share_save");
    assert!(
        save.find("published_vault_restricted: state.published_vault_is_restricted()")
            .expect("pass the session classification")
            < save.find("manage::save_from(").expect("shared writer"),
        "file_share_save must pass the flag before writing"
    );

    let writer = include_str!("../files/share/manage.rs");
    let save_from = writer
        .split("pub async fn save_from(")
        .nth(1)
        .expect("save_from");
    assert!(
        save_from
            .find("ensure_sharing_allowed(here)?")
            .expect("shared writer checks the flag")
            < save_from.find("let device").expect("first work"),
        "the shared writer must refuse before opening the source"
    );

    for (source, function, first_work) in [
        (
            include_str!("../file_sync/service.rs"),
            "pub fn start_for_active_instance(",
            "state.database()",
        ),
        (
            include_str!("../chat/peer/service.rs"),
            "pub fn start_for_active_instance<",
            "app.manage(",
        ),
    ] {
        let body = source.split(function).nth(1).expect(function);
        let guard = body
            .find("published_vault_is_restricted()")
            .or_else(|| body.find("ensure_not_published_test_vault()"))
            .unwrap_or_else(|| panic!("{function} never asks the published-vault flag"));
        let work = body.find(first_work).expect(first_work);
        assert!(guard < work, "{function} asks the flag after it began");
    }
}
