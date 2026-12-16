//! Starting the service for the instance just published and resolving what it needs from the open vault.

use super::{SyncDeps, SyncService};
use crate::error::{HaexError, Result};
use crate::instances::paths::get_app_local_data;
use crate::state::AppState;
use crate::sync::keys::{self};
use crate::sync::registry::SyncRegistry;
use crate::sync::replica::Replica;
use crate::sync::service_protocols::{files_deps, PeerDeps};
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

/// Resolves [`SyncDeps`] for the instance `state` just published, and starts
/// the service on `gate`. Called right after `open_instance`/`create_instance`
/// publish the active instance (spec 024); a failure at any step is logged
/// and this vault session simply does not sync (Constitution VII, FR-031).
pub async fn start_for_active_instance<R: Runtime>(app: &AppHandle<R>, state: &AppState) {
    // Spec 111 FR-005: the published test vault never syncs; no endpoint is bound, no server dialled.
    if state.published_vault_is_restricted() {
        log::info!("sync: the published test vault does not sync");
        return;
    }
    // Idempotent: a second vault session in the process finds it managed.
    let _ = app.manage(Arc::new(SyncRegistry::default()));
    let deps = match resolve_deps(app, state).await {
        Ok(deps) => deps,
        Err(error) => {
            log::warn!("sync: could not resolve sync state, this session will not sync: {error}");
            return;
        }
    };
    if let Err(error) = SyncService::start(state.gate(), deps) {
        log::warn!("sync: the sync service did not start: {error}");
    }
}

/// Reads the device keys, vault identity and server preferences genesis
/// left in the open vault, off the async runtime.
pub(super) async fn resolve_deps<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
) -> Result<SyncDeps<R>> {
    let db = state.database()?.database();
    let app_local_data = get_app_local_data(app)?;
    let installation_id_file = crate::identity::installation_id_path(&app_local_data);
    let installation_uuid = crate::identity::read_or_mint_installation_uuid(&installation_id_file)?;
    let for_read = Arc::clone(&db);
    let (device_keys, vault, relay_mode, nostr_relays, device) =
        tauri::async_runtime::spawn_blocking(move || {
            crate::storage::query::read(&for_read, |r| {
                let device_keys =
                    keys::load_device_keys(r, installation_uuid)?.ok_or_else(|| {
                        haex_crdt::Error::consumer("sync: no device keys after genesis")
                    })?;
                let vault = keys::vault_pubkey(r)?.ok_or_else(|| {
                    haex_crdt::Error::consumer("sync: no vault identity after genesis")
                })?;
                let servers = crate::sync::servers::read(r)?;
                let device =
                    crate::storage::known_devices::get_vault_device_uuid(r, installation_uuid)?;
                Ok((
                    device_keys,
                    vault,
                    servers.relay_mode(),
                    servers.effective_nostr_relays(),
                    device,
                ))
            })
        })
        .await
        .map_err(|e| HaexError::CrdtInit {
            reason: format!("sync deps join: {e}"),
        })?
        .map_err(HaexError::from)?;
    Ok(SyncDeps {
        replica: Arc::new(Replica::tracked(db, state.gate().clone())),
        keys: device_keys,
        vault,
        relay_mode,
        nostr_relays,
        bind_addr: crate::sync::endpoint::app_bind_addr(),
        app: app.clone(),
        peers: Some(PeerDeps {
            host: state.extensions(),
            db: state.database()?,
        }),
        files: files_deps(app, state, device)?,
    })
}
