//! The commands that remove a device from the vault and decide the requests of copies to join it.

use super::{runtime, OpenAdmission};
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::sync::admission;
use crate::sync::device_list;
use crate::sync::keys;
use crate::sync::registry::{SyncRegistry, SyncRuntime};
use serde::Deserialize;
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

#[derive(Debug, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct DeviceRemoveArgs {
    /// The device key as hex.
    pub device_pubkey: String,
}

/// Reads a device key written as 64 hex characters.
pub(super) fn parse_device(text: &str) -> Result<[u8; 32]> {
    crate::sync::presence::decode_hex(text)
        .ok()
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
        .ok_or_else(|| HaexError::InvalidInput {
            reason: "a device key has 64 hex characters".into(),
        })
}

/// Removes a device from the vault (spec 024, FR-026 to FR-028). Only a main
/// device may, and never for itself; the backend checks, not only the view.
#[tauri::command]
pub async fn device_remove(
    state: State<'_, AppState>,
    registry: State<'_, Arc<SyncRegistry>>,
    args: DeviceRemoveArgs,
) -> Result<()> {
    state.ensure_not_published_test_vault()?;
    let target = parse_device(&args.device_pubkey)?;
    remove_device_now(&runtime(&registry)?, target).await
}

/// What `device_remove` does once the running service is at hand: publishes
/// the removal, ends the device's session and forgets its address, and
/// tells the others and the view.
pub async fn remove_device_now(runtime: &Arc<SyncRuntime>, target: [u8; 32]) -> Result<()> {
    let (replica, own) = (Arc::clone(&runtime.replica), runtime.keys.clone());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let removal = tokio::task::spawn_blocking(move || {
        crate::sync::removal::remove_device(&replica, &own, &target, now)
    })
    .await
    .map_err(crate::sync::removal::RemovalError::from)??;
    runtime.node.forget(target, removal.endpoint_id);
    // The list changed behind `VaultDb`: wake the session and presence as a
    // commit would, so the others hear of it at once, and tell the view.
    (runtime.wake)();
    runtime.node.announce_devices_changed();
    Ok(())
}

/// The requests of copies to join the vault that wait for a decision.
pub(super) fn open_admissions(
    q: &mut impl crate::storage::query::Query,
) -> haex_crdt::Result<Vec<OpenAdmission>> {
    let Some(vault) = keys::vault_pubkey(q)? else {
        return Ok(Vec::new());
    };
    let valid = device_list::valid_lists(&device_list::load_all(q)?, &vault);
    let Some(effective) = device_list::effective(&valid) else {
        return Ok(Vec::new());
    };
    Ok(admission::load_open(q, &admission::settled(effective))?
        .into_iter()
        .map(|open| OpenAdmission {
            device_pubkey: keys::hex(&open.device),
            name: open.name,
            requested_at: open.requested_at,
        })
        .collect())
}

/// Whether this device's notice that it enrolled as a main device is still
/// unread.
pub(super) fn copy_notice_pending(
    q: &mut impl crate::storage::query::Query,
    device: uuid::Uuid,
) -> haex_crdt::Result<bool> {
    Ok(crate::storage::preferences::get(
        q,
        crate::storage::preferences::PrefScope::Device(device),
        admission::PREF_ENROLLED_AS_MAIN,
    )?
    .is_some())
}

#[derive(Debug, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct AdmissionDecideArgs {
    /// The key of the copy as hex.
    pub device_pubkey: String,
    /// `true` admits the copy, `false` keeps it out.
    pub admit: bool,
}

/// A main device's answer to the request of a copy of the vault file
/// (spec 024, FR-045). Nothing admits a copy without it; the backend checks
/// that this is a main device, not only the view.
#[tauri::command]
pub async fn admission_decide(
    state: State<'_, AppState>,
    registry: State<'_, Arc<SyncRegistry>>,
    args: AdmissionDecideArgs,
) -> Result<()> {
    state.ensure_not_published_test_vault()?;
    let target = parse_device(&args.device_pubkey)?;
    decide_admission_now(&runtime(&registry)?, target, args.admit).await
}

/// What `admission_decide` does once the running service is at hand: stores
/// the decision, and for an admission wakes the session and presence, so the
/// copy hears of it at once, and tells the view.
pub async fn decide_admission_now(
    runtime: &Arc<SyncRuntime>,
    target: [u8; 32],
    admit: bool,
) -> Result<()> {
    let (replica, own) = (Arc::clone(&runtime.replica), runtime.keys.clone());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    tokio::task::spawn_blocking(move || admission::decide(&replica, &own, &target, admit, now))
        .await
        .map_err(admission::AdmissionError::from)??;
    (runtime.wake)();
    runtime.node.announce_devices_changed();
    Ok(())
}

/// The user read that this copy enrolled itself as a main device.
#[tauri::command]
pub async fn sync_copy_notice_dismiss(state: State<'_, AppState>) -> Result<()> {
    let db = crate::state_utils::active_database(&state)?;
    let device = db.device_id();
    db.write(move |tx| {
        crate::storage::preferences::delete(
            tx,
            crate::storage::preferences::PrefScope::Device(device),
            admission::PREF_ENROLLED_AS_MAIN,
        )?;
        Ok(())
    })
    .await?;
    Ok(())
}
