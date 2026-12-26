// Production code does not `.unwrap()`: it returns the error or names the invariant in an `expect`
// (issue #1336, RULE-8). Set here rather than in `[lints.clippy]` so the lint covers the library
// only: integration tests and examples are test code, but clippy recognises only `cfg(test)` code
// and `#[test]` functions as such (`allow-unwrap-in-tests` in clippy.toml).
#![deny(clippy::unwrap_used)]

pub mod adapters;
pub mod agent_browser;
pub mod agent_host;
pub mod agent_memory;
pub mod agent_profiles;
mod app_setup;
#[cfg(feature = "voice")]
pub mod assistant;
#[cfg(not(feature = "voice"))]
#[path = "assistant_stub.rs"]
pub mod assistant;
#[cfg(feature = "voice")]
pub mod audio;
pub mod brain;
pub mod browser_bridge;
pub mod caller;
pub mod camera_gate;
pub mod catalog;
pub mod chat;
pub mod cli_tools;
pub mod compute;
pub mod consent;
pub mod contacts;
pub mod deep_link;
pub mod device;
pub mod diagnostic_log;
pub mod error;
pub mod extensions;
pub mod file_sync;
pub mod files;
pub mod hardware;
pub mod host_listeners;
pub mod identity;
pub mod instances;
pub mod link_camera;
pub mod llm;
pub mod local_data;
pub mod local_network;
pub mod local_time;
pub mod locks;
pub mod marketplace;
pub mod mcp_server;
pub mod message_history;
pub mod model_capabilities;
pub mod model_jobs;
pub mod models;
mod navigation_guard;
pub mod net_class;
pub mod notifications;
pub mod openers;
pub mod panic_report;
pub mod passwords;
pub mod patch;
#[cfg(test)]
mod permission_turn_tests;
pub mod platform;
#[cfg(feature = "platform-probe")]
pub mod platform_probe;
pub mod privacy;
pub mod prompt_park;
pub mod providers;
pub mod remote_storage;
pub mod report;
pub mod selftest;
pub mod state;
pub mod state_utils;
pub mod storage;
// STT catalog and command types are unconditional; audio capture is gated by `voice`.
pub mod pass_shortcut;
pub mod shared_files;
pub mod stt;
pub mod sync;
#[cfg(test)]
mod test_log;
pub mod tls;
pub mod tts;
pub mod vault_events;
pub mod vault_gate;
// Unconditional like `stt`, above — see `voice.rs`'s module doc for why
// the stub commands live in the same file as the real ones.
pub mod voice;
pub mod window_texts;
pub use error::{HaexError, Result};
pub use state::{ActiveInstanceHandle, AppState};

use catalog::commands::catalog_recommend_tiers;
use catalog::list_catalog;
use chat::action_commands::{respond_action_call, set_agent_actions};
use chat::choices::respond_choice;
use chat::commands::{
    abort_current_generation, abort_turn_by_id, inspect_attachment, read_attachment_preview,
    respond_tool_permission, send_message,
};
use chat::default_model::{model_load_status, resolve_default_model, use_session_model};
use chat::inject_commands::{chat_inject_message, chat_withdraw_injection};
use chat::model_loading::{active_model_info, load_model, select_model};
use chat::peer::commands::conversations::{
    chat_conversation_delete, chat_conversation_mute, chat_conversation_open_direct,
    chat_conversation_open_note, chat_conversation_protection, chat_conversations_list,
};
use chat::peer::commands::files::{
    chat_attachment_download, chat_attachment_open, chat_attachment_open_system,
    chat_attachment_read_text, chat_attachment_save, chat_attachment_size, chat_attachment_text,
};
use chat::peer::commands::messages::{
    chat_conversation_read, chat_conversation_viewing, chat_peer_messages_list, chat_peer_resend,
    chat_peer_send,
};
use chat::peer::commands::requests::{chat_request_answer, chat_request_card};
use chat::peer::commands::settings::{
    chat_blossom_check, chat_blossom_key, chat_blossom_key_candidates, chat_blossom_key_choose,
    chat_blossom_key_create, chat_blossom_key_remove, chat_blossom_server,
};
use chat::peer::commands::shares::{chat_peer_share_files, chat_share_resolve};
use chat::search::chat_search;
use chat::session::ChatState;
use chat::thread_commands::{
    create_thread, delete_thread, list_messages, list_threads, rename_thread,
};
use contacts::commands::cards::{
    contacts_block, contacts_block_contact, contacts_blocked, contacts_share_accept,
    contacts_share_build, contacts_share_options, contacts_share_preview, contacts_unblock,
};
use contacts::commands::contacts::{
    contacts_create, contacts_delete, contacts_get, contacts_group_delete, contacts_group_members,
    contacts_group_save, contacts_groups, contacts_list, contacts_photo, contacts_set_photo,
    contacts_update,
};
use contacts::commands::duplicates::{
    contacts_duplicates_keep_apart, contacts_duplicates_list, contacts_duplicates_merge,
};
use contacts::commands::phone::{
    contacts_phone_accounts, contacts_phone_confirm, contacts_phone_disable, contacts_phone_enable,
    contacts_phone_mass_delete, contacts_phone_review, contacts_phone_run,
    contacts_phone_set_target, contacts_phone_status,
};
use contacts::commands::targets::{contacts_phones, contacts_targets_remove, contacts_targets_set};
use device::commands::{current_device_info, list_vault_devices, update_device_alias};
use extensions::agent_tools::commands::{
    extension_agent_frame_ready, extension_agent_tools_set, extension_mcp_send,
};
use extensions::commands::background::{
    extension_background_activity_end, extension_background_activity_list,
};
use extensions::commands::dev::{
    extension_dev_confirm, extension_dev_load, extension_dev_mode_get, extension_dev_mode_set,
    extension_dev_unload,
};
use extensions::commands::frames::{
    extension_bridge_call, extension_dialog_resolve, extension_encrypted_folder_choose_resolve,
    extension_frame_close, extension_frame_open, extension_frame_reloaded,
    extension_host_context_set,
};
use extensions::commands::install::{extension_install, extension_install_preview};
use extensions::commands::manage::{
    extension_icon, extension_limits_get, extension_limits_set, extension_list,
    extension_logs_read, extension_purge_kept_data, extension_remove, extension_set_enabled,
};
use extensions::commands::model_grants::{
    extension_model_default_set, extension_model_grants_list, extension_model_grants_revoke,
    extension_model_grants_set,
};
use extensions::commands::peers::{
    extension_peer_invitation_answer, extension_peers_frame_overflow,
};
use extensions::commands::permissions::{
    extension_permission_cancel, extension_permission_remove, extension_permission_resolve,
    extension_permission_set, extension_permissions_list,
};
use extensions::commands::running_work::{extension_change_escalate, extension_running_work};
use hardware::get_hardware_info;
use instances::{
    active_instance_name, change_vault_passphrase, close_instance, create_instance,
    delete_instance, import_instance, list_instances, open_instance,
};
use marketplace::commands::{
    marketplace_catalog, marketplace_categories, marketplace_check_updates, marketplace_details,
    marketplace_download, marketplace_download_cancel, marketplace_download_discard,
    marketplace_icon, marketplace_known_updates, marketplace_list,
};
use marketplace::manage::{
    marketplace_credentials_candidates, marketplace_delete, marketplace_reorder, marketplace_save,
    marketplace_set_enabled, marketplace_test,
};
use models::commands::{
    cancel_model_download, check_huggingface_model_updates, delete_installed_model,
    download_model_from_catalog, download_model_from_hf, get_huggingface_model_details,
    import_model_from_file, install_huggingface_update, list_installed_models,
    preview_huggingface_install, search_huggingface_models,
};
#[cfg(feature = "llm-llamacpp")]
use models::context_commands::{get_model_context, model_context_report, set_model_context};
use models::download_check::model_download_check;
use models::stand_in::e2e_stand_in_models;
use openers::commands::{opener_mail_check, opener_mail_open};
use passwords::commands::attachments::{
    passwords_attachment_add, passwords_attachment_open, passwords_attachment_open_system,
    passwords_attachment_preview, passwords_attachment_remove, passwords_attachment_rename,
    passwords_attachment_save, passwords_attachment_text,
};
use passwords::commands::copy::passwords_copy;
use passwords::commands::history::{
    passwords_history_copy, passwords_history_get, passwords_history_list,
    passwords_history_restore, passwords_history_reveal,
};
use passwords::commands::import::{
    passwords_icon_preview, passwords_import_cancel, passwords_import_preview,
    passwords_import_report_save, passwords_import_run,
};
use passwords::commands::items::{passwords_create_item, passwords_update_item};
use passwords::commands::organize::{
    passwords_create_group, passwords_delete_tag, passwords_merge_tags, passwords_move,
    passwords_rename_tag, passwords_reorder_groups, passwords_set_tag_color, passwords_set_tags,
    passwords_tag_agent_profiles, passwords_update_group,
};
use passwords::commands::pass::{
    passwords_pass_code_check, passwords_pass_code_svg, passwords_pass_codes,
    passwords_pass_create, passwords_pass_set_parent, passwords_pass_update,
};
use passwords::commands::pass_import::{
    passwords_pass_import_cancel, passwords_pass_import_preview, passwords_pass_import_report_save,
    passwords_pass_import_save, passwords_pass_import_signature, passwords_pass_place_proposal,
};
use passwords::commands::pass_scan::{
    passwords_pass_capture_pdf, passwords_pass_codes_scan, passwords_pass_codes_scan_file,
};
use passwords::commands::passkeys::{
    passwords_passkey_delete, passwords_passkey_rename, passwords_passkey_unlink,
};
use passwords::commands::presets::{
    passwords_generate, passwords_preset_delete, passwords_preset_list, passwords_preset_save,
};
use passwords::commands::read::{
    passwords_copy_field, passwords_copy_text, passwords_get_item, passwords_load_overview,
    passwords_reveal, passwords_totp_code,
};
use passwords::commands::references::{
    passwords_item_key_names, passwords_reference_token, passwords_reference_usage,
    passwords_references_parse,
};
use passwords::commands::trash::{
    passwords_delete_permanently, passwords_empty_trash, passwords_restore, passwords_trash,
};
use passwords::commands::usage::passwords_item_usage;
use providers::capabilities::set_model_user_capabilities;
use providers::connect::{
    cancel_cli_delegate_connect, connect_cli_delegate, submit_cli_delegate_code,
    DelegateConnectState,
};
use providers::provider_models::{
    add_provider_model, remove_provider_model, rename_provider_model, set_provider_models_hidden,
};
use providers::provider_settings::{set_provider_display_name, set_provider_enabled};
use providers::set_connection::set_provider_connection;
use providers::sign_out::sign_out_cli_delegate;
use providers::unverified::cli_delegate_unverified_approvals;
use providers::{
    add_provider, delete_provider, list_provider_models, list_providers, refresh_provider_models,
};
use remote_storage::commands::{
    storage_connection_remove, storage_connection_save, storage_credentials_candidates,
    storage_dialog_resolve, storage_folder_create, storage_host_key_accept, storage_list,
    storage_removal_preview, storage_remove, storage_save, storage_space, storage_ssh_key_generate,
    storage_test,
};
use storage::preferences_commands::{clear_pref, get_pref, set_pref};
use storage::wm_session_commands::{
    wm_session_load, wm_session_restore_get, wm_session_restore_set, wm_session_save,
};
use stt::commands::{
    download_stt_model, list_installed_stt_models, list_stt_catalog, stt_recommend_tiers,
};
use tts::commands::{
    assistant_tts_preview, chat_message_speak, chat_message_speak_stop, delete_tts_model,
    download_tts_voice, list_installed_tts_voices, list_tts_catalog, tts_speech_models,
    tts_voices_list,
};
use voice::{
    cancel_voice_recording, invalidate_stt_model_cache, start_voice_recording, stop_voice_recording,
};
include!("command_list.rs");
include!("invoke_handler.rs");

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// Builds and starts the haex-vault Tauri application.
pub fn run() {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    // Spec 021: an agent started haex-vault as its MCP server; no window, no vault, no Tauri.
    if first.as_deref() == Some(mcp_server::helper::FLAG) {
        std::process::exit(mcp_server::helper::run_process(args));
    }
    if first.as_deref() == Some("--internal-cli-delegate-approval-bridge") {
        let Some(socket_flag) = args.next().filter(|arg| arg == "--socket") else {
            eprintln!("missing --socket for CLI delegate approval bridge");
            return;
        };
        let _ = socket_flag;
        let Some(socket_path) = args.next() else {
            eprintln!("missing socket path for CLI delegate approval bridge");
            return;
        };
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                eprintln!("failed to start approval bridge runtime: {error}");
                return;
            }
        };
        if let Err(error) = runtime.block_on(
            adapters::cli_delegate::permission_mcp_server::run_bridge_process(
                std::path::Path::new(&socket_path),
            ),
        ) {
            eprintln!("CLI delegate approval bridge failed: {error}");
        }
        return;
    }
    // One gate per app process: it is managed as state and wraps the invoke handler below, so
    // every request passes through it.
    let gate = vault_gate::VaultGate::new();
    let builder = tauri::Builder::default().manage(AppState::new(gate.clone()));
    let builder = builder.manage(gate.clone());
    let builder = builder.manage(ChatState::with_children(gate.children()));
    let builder = builder.manage(DelegateConnectState::new());
    // Spec 085: the camera is allowed only while the link sheet's scanner is open.
    let builder = builder.manage(camera_gate::CameraGate::default());
    // Spec 085 (research R4): the camera the link sheet reads natively where the webview's is no use.
    let builder = builder.manage(link_camera::LinkCamera::default());
    let builder = builder.manage(models::cancel::DownloadRegistry::default());
    let builder = builder.manage(chat::model_checks::ModelCheckState::default());
    let builder = builder.manage(voice::VoiceState::new());
    let builder = builder.manage(assistant::commands::AssistantDriver::default());
    // Spec 066 FR-045a: the own tones assigned on this device, ready to play.
    #[cfg(feature = "voice")]
    let builder = builder.manage(assistant::custom_tones::ToneBank::default());
    // Spec 066 FR-016a: the speaker model once loaded, and the enrolment that runs.
    #[cfg(feature = "voice")]
    let builder = builder
        .manage(assistant::speakers::SpeakerModel::default())
        .manage(assistant::speakers::Enrolment::default());
    // Spec 066 FR-049: the one recording session of an own voice.
    #[cfg(feature = "voice")]
    let builder = builder.manage(tts::clone_commands::CloneSessions::default());
    let builder = builder.manage(marketplace::MarketplaceState::default());
    // Spec 051: one run of the sync with the phone's address book at a time.
    let builder = builder.manage(std::sync::Arc::new(
        contacts::phone::trigger::PhoneRuns::default(),
    ));
    // Spec 024: commands reach the sync service of the open vault through this registry, and the
    // start page's link join runs without a vault.
    let builder = builder.manage(std::sync::Arc::new(sync::registry::SyncRegistry::default()));
    let builder = builder.manage(sync::link::join_task::LinkJoin::default());
    // Spec 017: files of extensions for their sandboxed frames.
    let builder = extensions::protocol::handler::register(builder);
    // Spec 051 (research R13): QR codes of vault addresses from the camera, on phones only.
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        // Password manager (spec 034, research R9): used from Rust only, so a copied secret and its
        // timed clearing never pass through the webview. No JS permission is granted for it.
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        // Spec 017 US8: system notifications of extensions, with clicks (desktop: forked, Cargo.toml).
        .plugin(tauri_plugin_notification::init())
        // Spec 043 (ADR-0010): Android platform code; does nothing elsewhere.
        .plugin(tauri_plugin_haex_android::init())
        .plugin(tauri_plugin_deep_link::init())
        // Spec 085 (research R5): the camera only while the link sheet's scanner is open; every
        // other request keeps the system's own behavior.
        .on_permission_request(|webview, kind| {
            use tauri::Manager;
            webview
                .try_state::<camera_gate::CameraGate>()
                .map_or(tauri::webview::PermissionResponse::Default, |gate| {
                    gate.answer(kind)
                })
        })
        .setup(app_setup::setup)
        .invoke_handler(gate.wrap(invoke_handler()))
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| match event {
            // Closing the window or quitting from the system menu is the user leaving: it goes
            // through the same close as the lock control, and the process ends when it is done
            // (spec 013 FR-007). A relaunch is the app restarting itself and must pass.
            tauri::RunEvent::WindowEvent {
                event: tauri::WindowEvent::CloseRequested { api, .. },
                ..
            } => {
                if instances::take_over_exit(app) {
                    api.prevent_close();
                }
            }
            tauri::RunEvent::ExitRequested { code, api, .. } => {
                let relaunching = code == Some(tauri::RESTART_EXIT_CODE);
                if !relaunching && instances::take_over_exit(app) {
                    api.prevent_exit();
                }
            }
            // Spec 043 (FR-018, research R5): back in the foreground, the sync catches up at once
            // instead of on its next tick. Nothing runs on `Suspended`: no background sync.
            #[cfg(target_os = "android")]
            tauri::RunEvent::Resumed => {
                sync::resume::wake_app(app, sync::resume::Wake::Resumed);
                // Spec 051 (FR-020): changes of the phone's address book from the time away.
                contacts::phone::trigger::start(app);
            }
            // Spec 043 (research R4): Android keeps the process of a finished activity cached.
            // End it, so the next start is a new process at the vault picker (ADR-0003).
            #[cfg(target_os = "android")]
            tauri::RunEvent::Exit => platform::end_process(0),
            _ => {}
        });
}
