//! The commands of linking a device: showing and reading codes, joining a vault, and continuing or cancelling paused links.

use super::{host, parse_device, runtime, SyncServers};
use crate::chat::session::ChatState;
use crate::error::{HaexError, Result};
use crate::instances::passphrase::Passphrase;
use crate::instances::{open_and_start, InstanceInfo};
use crate::state::AppState;
use crate::sync::events::{self, LINK_JOIN_STATE_CHANGED};
use crate::sync::link::join_task::{JoinArgs, JoinConfig, LinkJoin};
use crate::sync::link::status::{LinkCodeInfo, LinkJoinState};
use crate::sync::link::text;
use crate::sync::registry::SyncRegistry;
use crate::sync::servers;
use crate::voice::VoiceState;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{AppHandle, State};
use ts_rs::TS;

/// Shows a new link code (main device only, `NotMainDevice` otherwise).
#[tauri::command]
pub async fn link_code_create(
    state: State<'_, AppState>,
    registry: State<'_, Arc<SyncRegistry>>,
) -> Result<LinkCodeInfo> {
    state.ensure_not_published_test_vault()?;
    let runtime = runtime(&registry)?;
    let name = state.active_name()?.ok_or(HaexError::NoActiveInstance)?;
    runtime.link.create_code(&runtime, &name).await
}

#[derive(Debug, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct LinkTextParseArgs {
    pub text: String,
}

/// What a link text or a plain code says (spec 085): the new installation fills its form with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct LinkText {
    /// The code as shown, in groups of four.
    pub code: String,
    #[ts(optional)]
    pub vault_name: Option<String>,
    /// Absent when the text names no server: the built-in ones stay.
    #[ts(optional)]
    pub servers: Option<SyncServers>,
    /// Servers left out because they were no valid address or over a limit.
    pub dropped_servers: u32,
}

/// Reads a link text or a plain code. Works with no vault open, like `link_join_start`.
#[tauri::command]
pub fn link_text_parse(args: LinkTextParseArgs) -> Result<LinkText> {
    let parsed = text::parse(&args.text).map_err(|error| match error {
        text::LinkTextError::NotALinkCode => HaexError::NotALinkCode,
        text::LinkTextError::UnsupportedVersion => HaexError::UnsupportedVersion,
    })?;
    Ok(LinkText {
        code: parsed.code.display(),
        vault_name: parsed.vault_name,
        servers: parsed.servers.map(SyncServers::from),
        dropped_servers: parsed.dropped_servers,
    })
}

/// Withdraws the live code.
#[tauri::command]
pub async fn link_code_cancel(registry: State<'_, Arc<SyncRegistry>>) -> Result<()> {
    host(&registry)?.cancel();
    Ok(())
}

#[derive(Debug, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct LinkConfirmArgs {
    /// Whether the new device also becomes a main device.
    pub as_main_device: bool,
}

/// The user's yes for the new device that proved the code.
#[tauri::command]
pub async fn link_confirm(
    state: State<'_, AppState>,
    registry: State<'_, Arc<SyncRegistry>>,
    args: LinkConfirmArgs,
) -> Result<()> {
    state.ensure_not_published_test_vault()?;
    host(&registry)?.confirm(args.as_main_device)
}

/// The user's no.
#[tauri::command]
pub async fn link_reject(registry: State<'_, Arc<SyncRegistry>>) -> Result<()> {
    host(&registry)?.reject()
}

#[derive(Debug, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct LinkJoinStartArgs {
    pub code: String,
    pub vault_name: String,
    pub device_name: String,
    #[ts(type = "string")]
    pub passphrase: Passphrase,
    /// The servers the vault's devices find each other through, when they are
    /// not the built-in ones; omitted `servers` means the built-in ones, while
    /// explicit `disabled` entries can switch any listed server off.
    #[serde(default)]
    #[ts(optional)]
    pub servers: Option<SyncServers>,
}

/// Starts joining a vault with a code; the vault is created here, with its
/// own passphrase, and only stays when the link finishes.
#[tauri::command]
pub async fn link_join_start(
    app: AppHandle,
    state: State<'_, AppState>,
    join: State<'_, LinkJoin>,
    args: LinkJoinStartArgs,
) -> Result<LinkJoinState> {
    state.gate().ensure_can_open()?;
    let config = match &args.servers {
        Some(servers) => {
            let config = servers::ServerConfig::from(servers.clone());
            servers::validate(&config).map_err(|reason| HaexError::InvalidInput { reason })?;
            JoinConfig::with_servers(config)
        }
        None => JoinConfig::production(),
    };
    crate::sync::connection_commands::forward_changes(join.connections(), &app);
    let emit_app = app.clone();
    let emit = Arc::new(move |state: &LinkJoinState| {
        events::emit(&emit_app, LINK_JOIN_STATE_CHANGED, state.clone());
    });
    join.start(
        &app,
        emit,
        JoinArgs {
            code: args.code,
            vault_name: args.vault_name,
            device_name: args.device_name,
            passphrase: args.passphrase,
        },
        config,
    )
    .await
}

/// A vault whose link is paused, as the start page lists it (spec 106, FR-015).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct PausedVaultInfo {
    pub name: String,
    /// Milliseconds since the epoch when its link can no longer be continued.
    #[ts(type = "number")]
    pub expires_at: u64,
}

/// The vaults whose link was paused when the app closed and may still be continued. Works with no
/// vault open, like the other join commands.
#[tauri::command]
pub fn link_paused_vaults(
    app: AppHandle,
    join: State<'_, LinkJoin>,
) -> Result<Vec<PausedVaultInfo>> {
    // The vault of a join that runs now carries the marker too (an app that is ended during the
    // transfer keeps it); it is not one to continue a second time.
    if join.is_running() {
        return Ok(Vec::new());
    }
    let dir = crate::instances::paths::vault_paths(&app)?.vaults_dir();
    Ok(
        crate::instances::paused::list_paused(&dir, std::time::SystemTime::now())
            .into_iter()
            .map(|vault| PausedVaultInfo {
                name: vault.name,
                expires_at: vault.expires_at,
            })
            .collect(),
    )
}

#[derive(Debug, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct LinkResumeAfterRestartArgs {
    pub vault_name: String,
    #[ts(type = "string")]
    pub passphrase: Passphrase,
}

/// Goes on with a link that was paused when the app closed: opens its vault again with the
/// passphrase and dials the main device. A wrong passphrase is `WrongPassphrase` and leaves the
/// vault and its marker as they were.
#[tauri::command]
pub async fn link_join_resume_after_restart(
    app: AppHandle,
    state: State<'_, AppState>,
    join: State<'_, LinkJoin>,
    args: LinkResumeAfterRestartArgs,
) -> Result<LinkJoinState> {
    state.gate().ensure_can_open()?;
    crate::sync::connection_commands::forward_changes(join.connections(), &app);
    let emit_app = app.clone();
    let emit = Arc::new(move |state: &LinkJoinState| {
        events::emit(&emit_app, LINK_JOIN_STATE_CHANGED, state.clone());
    });
    join.resume_after_restart(
        &app,
        emit,
        &args.vault_name,
        args.passphrase,
        JoinConfig::production(),
    )
    .await
}

#[derive(Debug, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct LinkPausedVaultRemoveArgs {
    pub vault_name: String,
}

/// Gives up a paused link whose vault waits on this device: the vault goes. Only a vault with the
/// paused marker, and not while a join runs.
#[tauri::command]
pub async fn link_paused_vault_remove(
    app: AppHandle,
    join: State<'_, LinkJoin>,
    args: LinkPausedVaultRemoveArgs,
) -> Result<()> {
    if join.status().is_some_and(|state| {
        !matches!(
            state,
            LinkJoinState::Done { .. } | LinkJoinState::Failed { .. }
        )
    }) {
        return Err(HaexError::InvalidInput {
            reason: "a link is in progress".into(),
        });
    }
    let db_path = crate::instances::paths::get_instance_path(&app, &args.vault_name)?;
    if !crate::instances::paused::is_paused(&db_path) {
        return Err(HaexError::NotFound {
            name: args.vault_name,
        });
    }
    if crate::instances::cleanup::take_back(&db_path) {
        Ok(())
    } else {
        Err(HaexError::InvalidInput {
            reason: "the vault could not be removed".into(),
        })
    }
}

/// Where the join stands.
#[tauri::command]
pub async fn link_join_status(join: State<'_, LinkJoin>) -> Result<LinkJoinState> {
    join.status().ok_or_else(|| HaexError::InvalidInput {
        reason: "no link was started".into(),
    })
}

/// Opens the vault of the link that has just finished, with the passphrase the link was started or
/// continued with (spec 127, FR-019). It is taken out for this one call: a second one, or one
/// without a finished link, is `InvalidInput`, and the vault then opens like any other.
#[tauri::command]
pub async fn link_join_open(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: State<'_, ChatState>,
    voice: State<'_, VoiceState>,
    join: State<'_, LinkJoin>,
) -> Result<InstanceInfo> {
    let (name, passphrase) = join
        .take_finished()
        .ok_or_else(|| HaexError::InvalidInput {
            reason: "no finished link waits to be opened".into(),
        })?;
    open_and_start(app, &state, &chat, &voice, name, passphrase).await
}

/// Tries to continue a paused join now, instead of waiting for the next retry; does nothing in any
/// other state.
#[tauri::command]
pub async fn link_join_resume_now(join: State<'_, LinkJoin>) -> Result<()> {
    join.resume_now();
    Ok(())
}

/// Cancels the join; its vault is removed.
#[tauri::command]
pub async fn link_join_cancel(join: State<'_, LinkJoin>) -> Result<()> {
    join.cancel().await;
    Ok(())
}

/// The links of `runtime`'s vault that are paused now.
pub(super) async fn paused_links(
    runtime: &Arc<crate::sync::registry::SyncRuntime>,
) -> Result<Vec<crate::sync::link::paused::PausedLink>> {
    let runtime = Arc::clone(runtime);
    tokio::task::spawn_blocking(move || {
        crate::sync::link::paused::list(
            &runtime.replica,
            runtime.vault,
            crate::sync::link::host_task::now_ms(),
            runtime.link.live_remote().as_deref(),
            &runtime.resume,
        )
    })
    .await
    .map_err(|e| HaexError::CrdtInit {
        reason: format!("link task: {e}"),
    })?
    .map_err(HaexError::from)
}

/// The links a new device broke off and that can still be continued.
#[tauri::command]
pub async fn link_paused_list(
    registry: State<'_, Arc<SyncRegistry>>,
) -> Result<Vec<crate::sync::link::paused::PausedLink>> {
    paused_links(&runtime(&registry)?).await
}

#[derive(Debug, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct LinkPausedCancelArgs {
    /// The link id as hex.
    pub link_id: String,
}

/// Gives up a paused link: its record goes and a new device that returns is refused.
#[tauri::command]
pub async fn link_paused_cancel(
    registry: State<'_, Arc<SyncRegistry>>,
    args: LinkPausedCancelArgs,
) -> Result<()> {
    let link_id = parse_device(&args.link_id)?;
    let runtime = runtime(&registry)?;
    let _cancel = runtime.resume.block_and_stop(&link_id).await;
    let replica = Arc::clone(&runtime.replica);
    let known =
        tokio::task::spawn_blocking(move || crate::sync::link::paused::cancel(&replica, &link_id))
            .await
            .map_err(|e| HaexError::CrdtInit {
                reason: format!("link task: {e}"),
            })??;
    if known {
        Ok(())
    } else {
        Err(HaexError::InvalidInput {
            reason: "no such paused link".into(),
        })
    }
}
