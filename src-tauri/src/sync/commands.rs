//! Tauri commands of the own-device sync (spec 024, contracts/
//! tauri-commands.md): linking a device. The main device's commands need the
//! running sync service of the open vault; the join commands run on the
//! start page, with no vault open.

use std::sync::Arc;

use crate::error::{HaexError, Result};
use crate::sync::link::host_task::LinkHost;
use crate::sync::registry::{SyncRegistry, SyncRuntime};

mod link;
mod membership;
mod server_lists;
mod status;

use link::paused_links;
pub use link::{
    __cmd__link_code_cancel, __cmd__link_code_create, __cmd__link_confirm, __cmd__link_join_cancel,
    __cmd__link_join_open, __cmd__link_join_resume_after_restart, __cmd__link_join_resume_now,
    __cmd__link_join_start, __cmd__link_join_status, __cmd__link_paused_cancel,
    __cmd__link_paused_list, __cmd__link_paused_vault_remove, __cmd__link_paused_vaults,
    __cmd__link_reject, __cmd__link_text_parse, __tauri_command_name_link_code_cancel,
    __tauri_command_name_link_code_create, __tauri_command_name_link_confirm,
    __tauri_command_name_link_join_cancel, __tauri_command_name_link_join_open,
    __tauri_command_name_link_join_resume_after_restart, __tauri_command_name_link_join_resume_now,
    __tauri_command_name_link_join_start, __tauri_command_name_link_join_status,
    __tauri_command_name_link_paused_cancel, __tauri_command_name_link_paused_list,
    __tauri_command_name_link_paused_vault_remove, __tauri_command_name_link_paused_vaults,
    __tauri_command_name_link_reject, __tauri_command_name_link_text_parse, link_code_cancel,
    link_code_create, link_confirm, link_join_cancel, link_join_open,
    link_join_resume_after_restart, link_join_resume_now, link_join_start, link_join_status,
    link_paused_cancel, link_paused_list, link_paused_vault_remove, link_paused_vaults,
    link_reject, link_text_parse, LinkConfirmArgs, LinkJoinStartArgs, LinkPausedCancelArgs,
    LinkPausedVaultRemoveArgs, LinkResumeAfterRestartArgs, LinkText, LinkTextParseArgs,
    PausedVaultInfo,
};
pub use membership::{
    __cmd__admission_decide, __cmd__device_remove, __cmd__sync_copy_notice_dismiss,
    __tauri_command_name_admission_decide, __tauri_command_name_device_remove,
    __tauri_command_name_sync_copy_notice_dismiss, admission_decide, decide_admission_now,
    device_remove, remove_device_now, sync_copy_notice_dismiss, AdmissionDecideArgs,
    DeviceRemoveArgs,
};
use membership::{copy_notice_pending, open_admissions, parse_device};
pub use server_lists::{
    __cmd__sync_servers_defaults, __cmd__sync_servers_end_grace, __cmd__sync_servers_get,
    __cmd__sync_servers_grace_get, __cmd__sync_servers_set,
    __tauri_command_name_sync_servers_defaults, __tauri_command_name_sync_servers_end_grace,
    __tauri_command_name_sync_servers_get, __tauri_command_name_sync_servers_grace_get,
    __tauri_command_name_sync_servers_set, sync_servers_defaults, sync_servers_end_grace,
    sync_servers_get, sync_servers_grace_get, sync_servers_set, ServerKind, ServersGrace,
    SyncServers,
};
pub use status::{
    __cmd__sync_status, __cmd__vault_public_identity, __tauri_command_name_sync_status,
    __tauri_command_name_vault_public_identity, device_list_unverifiable, public_identity,
    sync_status, this_device, vault_public_identity, OpenAdmission, SyncStatus, ThisDevice,
    VaultPublicIdentity,
};

/// The running service of the open vault, or `NoActiveInstance`.
fn runtime(registry: &SyncRegistry) -> Result<Arc<SyncRuntime>> {
    registry.get().ok_or(HaexError::NoActiveInstance)
}

fn host(registry: &SyncRegistry) -> Result<LinkHost> {
    Ok(runtime(registry)?.link.clone())
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
