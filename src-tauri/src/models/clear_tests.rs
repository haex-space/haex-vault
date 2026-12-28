//! The owner of the kind `models` (spec 112 T034): refused while a download runs, and the chat's
//! operation slot is held for the whole deletion.

use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri::{AppHandle, Manager};

use super::*;
use crate::chat::session::ChatState;

fn app() -> AppHandle<tauri::test::MockRuntime> {
    mock_builder()
        .manage(DownloadRegistry::default())
        .manage(ChatState::new())
        .build(mock_context(noop_assets()))
        .expect("mock app")
        .handle()
        .clone()
}

#[test]
fn nothing_running_means_the_models_may_be_deleted() {
    assert_eq!(ModelsOwner::new(app()).busy(), None);
}

#[test]
fn a_running_download_refuses_the_deletion_until_it_ends() {
    let app = app();
    let owner = ModelsOwner::new(app.clone());
    let downloads = app.state::<DownloadRegistry>();

    let download = downloads.try_begin("qwen3-4b").unwrap();
    assert_eq!(
        owner.busy().as_deref(),
        Some("a model download or import is running")
    );

    drop(download);
    assert_eq!(owner.busy(), None);
}

#[test]
fn a_running_import_refuses_the_deletion_until_it_ends() {
    let app = app();
    let owner = ModelsOwner::new(app.clone());
    let downloads = app.state::<DownloadRegistry>();

    let import = downloads.begin_import().unwrap();
    assert!(owner.busy().is_some());

    drop(import);
    assert_eq!(owner.busy(), None);
}

#[test]
fn the_chat_slot_is_held_from_before_the_deletion_until_after() {
    let app = app();
    let owner = ModelsOwner::new(app.clone());
    let chat = app.state::<ChatState>();

    owner.before().unwrap();
    assert!(
        chat.acquire_operation().is_err(),
        "no import or model load starts meanwhile"
    );

    owner.after();
    assert!(chat.acquire_operation().is_ok());
}

#[test]
fn a_chat_operation_that_runs_stops_the_deletion_before_anything_changes() {
    let app = app();
    let owner = ModelsOwner::new(app.clone());
    let chat = app.state::<ChatState>();
    let _running = chat.acquire_operation().unwrap();

    assert!(owner.before().is_err());
}
