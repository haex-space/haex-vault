//! What the device list view shows: this device's place in the vault, its public identity and what waits for an answer.

use super::{copy_notice_pending, open_admissions, paused_links};
use crate::error::{HaexError, Result};
use crate::instances::paths::get_app_local_data;
use crate::state::AppState;
use crate::sync::device_list;
use crate::sync::keys;
use crate::sync::link::status::LinkingStatus;
use crate::sync::registry::SyncRegistry;
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, State};
use ts_rs::TS;

/// What this device is in the vault (spec 024, FR-034).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum ThisDevice {
    Main,
    Linked,
    /// Not on the device list yet: a copy of the vault waits for a main
    /// device to admit it (FR-044).
    AwaitingAdmission,
    /// The list says it was removed and it no longer syncs (FR-027).
    Removed,
}

/// One open request to join the vault (FR-045).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct OpenAdmission {
    pub device_pubkey: String,
    pub name: String,
    #[ts(type = "number")]
    pub requested_at: u64,
}

/// What the device list view needs besides the devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub this_device: ThisDevice,
    pub open_admissions: Vec<OpenAdmission>,
    pub linking: Option<LinkingStatus>,
    /// This vault file is the copy of a main device and this device enrolled
    /// itself as a main device; the user has not read that yet (FR-044).
    pub copy_enrolled_as_main: bool,
    /// The vault holds device lists, but none of them verifies against the vault identity: a vault
    /// file that was signed under other texts (spec 054, FR-016). Syncing is not possible until a
    /// device list is made again; the data stays readable.
    pub device_list_unverifiable: bool,
    /// Links a new device broke off and may continue (spec 106): they stay for the retention
    /// time, also over a restart of this device.
    pub paused_links: Vec<crate::sync::link::paused::PausedLink>,
}

/// The public key of the vault identity (FR-046).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct VaultPublicIdentity {
    /// Nostr `npub` form, naming the vault in member lists and rights; not an invitation address.
    pub npub: String,
    pub hex: String,
}

/// Reads this device's place in the vault from the lists and the vault
/// secret.
pub fn this_device(
    q: &mut impl crate::storage::query::Query,
    own: &[u8; 32],
) -> haex_crdt::Result<ThisDevice> {
    let vault = keys::vault_pubkey(q)?.unwrap_or([0; 32]);
    let valid = device_list::valid_lists(&device_list::load_all(q)?, &vault);
    let Some(effective) = device_list::effective(&valid) else {
        return Ok(ThisDevice::AwaitingAdmission);
    };
    if effective.list.removes(own) {
        return Ok(ThisDevice::Removed);
    }
    Ok(match effective.list.device(own) {
        Some(device) if device.role == device_list::Role::Main => ThisDevice::Main,
        Some(_) => ThisDevice::Linked,
        None => ThisDevice::AwaitingAdmission,
    })
}

/// Reads the vault's public identity as `npub` and hex.
pub fn public_identity(
    q: &mut impl crate::storage::query::Query,
) -> haex_crdt::Result<Option<VaultPublicIdentity>> {
    use nostr::nips::nip19::ToBech32;
    let Some(pubkey) = keys::vault_pubkey(q)? else {
        return Ok(None);
    };
    let key = nostr::key::PublicKey::from_slice(&pubkey)
        .map_err(|e| haex_crdt::Error::consumer(e.to_string()))?;
    // Encoding a public key cannot fail: `ToBech32::Err` is `Infallible`, so
    // the `Ok` pattern is irrefutable. Mapping the error would call a method
    // on an uninhabited value, which newer rustc flags as unreachable code.
    let Ok(npub) = key.to_bech32();
    Ok(Some(VaultPublicIdentity {
        npub,
        hex: keys::hex(&pubkey),
    }))
}

/// Who is this device, what waits for an answer, and is a link going on.
#[tauri::command]
pub async fn sync_status(
    app: AppHandle,
    state: State<'_, AppState>,
    registry: State<'_, Arc<SyncRegistry>>,
) -> Result<SyncStatus> {
    let installation_id_file = crate::identity::installation_id_path(&get_app_local_data(&app)?);
    let installation = crate::identity::read_or_mint_installation_uuid(&installation_id_file)
        .map_err(HaexError::from)?;
    let db = crate::state_utils::active_database(&state)?;
    let device = db.device_id();
    let (this, open_admissions, copy_enrolled_as_main, device_list_unverifiable) = db
        .read(move |r| {
            let this = match keys::load_device_keys(r, installation)? {
                Some(own) => this_device(r, &own.device_pubkey)?,
                None => ThisDevice::AwaitingAdmission,
            };
            Ok((
                this,
                open_admissions(r)?,
                copy_notice_pending(r, device)?,
                device_list_unverifiable(r)?,
            ))
        })
        .await?;
    let runtime = registry.get();
    let paused_links = match &runtime {
        Some(runtime) => paused_links(runtime).await?,
        None => Vec::new(),
    };
    Ok(SyncStatus {
        this_device: this,
        open_admissions,
        linking: runtime.and_then(|runtime| runtime.link.status()),
        copy_enrolled_as_main,
        device_list_unverifiable,
        paused_links,
    })
}

/// Whether the vault holds stored device lists of which none verifies against the vault identity.
/// A vault without any list is not this case (a fresh copy waits for its first list).
pub fn device_list_unverifiable(
    q: &mut impl crate::storage::query::Query,
) -> haex_crdt::Result<bool> {
    let Some(vault) = keys::vault_pubkey(q)? else {
        return Ok(false);
    };
    let rows = device_list::load_all(q)?;
    Ok(!rows.is_empty() && device_list::valid_lists(&rows, &vault).is_empty())
}

/// The public key of the vault identity; `NoActiveInstance` without an open
/// vault, an error when the vault has none yet.
#[tauri::command]
pub async fn vault_public_identity(state: State<'_, AppState>) -> Result<VaultPublicIdentity> {
    let db = crate::state_utils::active_database(&state)?;
    db.read(|r| public_identity(r))
        .await?
        .ok_or_else(|| HaexError::InvalidInput {
            reason: "the vault has no identity yet".into(),
        })
}
