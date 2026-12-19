//! The server lists devices find each other through, with the commands that read, store and phase them out.

use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::sync::registry::SyncRegistry;
use crate::sync::servers;
use crate::sync::servers_grace::RelayKind;
use crate::sync::servers_grace_store;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

/// The servers devices find each other through (FR-008).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct SyncServers {
    /// The servers added besides the built-in ones.
    pub nostr_relays: Vec<String>,
    pub iroh_relays: Vec<String>,
    /// The servers, built-in or added, of either kind, that are switched off.
    pub disabled: Vec<String>,
}

/// The relays that are still in use although the person removed or switched them off (spec 105,
/// FR-004): kept for the grace period so devices with the old lists can still find this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct ServersGrace {
    /// When the grace period ends by date, in milliseconds since the epoch.
    #[ts(type = "number")]
    pub ends_at_ms: u64,
    pub nostr_relays: Vec<String>,
    pub iroh_relays: Vec<String>,
}

/// Which list a relay is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "lowercase")]
pub enum ServerKind {
    Nostr,
    Iroh,
}

impl From<ServerKind> for RelayKind {
    fn from(kind: ServerKind) -> Self {
        match kind {
            ServerKind::Nostr => RelayKind::Nostr,
            ServerKind::Iroh => RelayKind::Iroh,
        }
    }
}

impl From<SyncServers> for servers::ServerConfig {
    fn from(args: SyncServers) -> Self {
        Self {
            nostr_relays: args.nostr_relays,
            iroh_relays: args.iroh_relays,
            disabled: args.disabled,
        }
    }
}

impl From<servers::ServerConfig> for SyncServers {
    fn from(config: servers::ServerConfig) -> Self {
        Self {
            nostr_relays: config.nostr_relays,
            iroh_relays: config.iroh_relays,
            disabled: config.disabled,
        }
    }
}

/// The built-in servers, as `nostrRelays` and `irohRelays` (nothing is
/// switched off). Needs no vault, so the landing page's link form can show
/// them too.
#[tauri::command]
pub fn sync_servers_defaults() -> SyncServers {
    SyncServers {
        nostr_relays: servers::default_nostr_relays(),
        iroh_relays: servers::default_iroh_relays(),
        disabled: Vec::new(),
    }
}

/// The servers as stored: the ones added and the ones switched off. The
/// built-in servers are listed by `sync_servers_defaults`.
#[tauri::command]
pub async fn sync_servers_get(state: State<'_, AppState>) -> Result<SyncServers> {
    let db = crate::state_utils::active_database(&state)?;
    let config = db.read(|r| servers::read(r)).await?;
    Ok(config.into())
}

/// Stores the servers. Both the iroh relays and the Nostr relays apply at once to the running
/// session (spec 105).
#[tauri::command]
pub async fn sync_servers_set(
    state: State<'_, AppState>,
    registry: State<'_, Arc<SyncRegistry>>,
    args: SyncServers,
) -> Result<()> {
    state.ensure_not_published_test_vault()?;
    let config = servers::ServerConfig::from(args);
    servers::validate(&config).map_err(|reason| HaexError::InvalidInput { reason })?;
    let _servers_guard = state.lock_sync_servers().await;
    let db = crate::state_utils::active_database(&state)?;
    let stored = config.clone();
    let own = registry.get().map(|runtime| runtime.node.device_pubkey());
    let now_ms = crate::sync::servers_follow::Clock::system().now_ms;
    db.write(move |tx| servers_grace_store::store_change(tx, &stored, own.as_ref(), now_ms))
        .await?;
    if let Some(runtime) = registry.get() {
        runtime.servers.apply_now(&runtime.node).await;
    }
    Ok(())
}

/// The relays being phased out, or `None` when none is. The record's relays minus the ones the
/// person's lists name (data-model.md, "Phased-out relays").
#[tauri::command]
pub async fn sync_servers_grace_get(
    state: State<'_, AppState>,
    registry: State<'_, Arc<SyncRegistry>>,
) -> Result<Option<ServersGrace>> {
    let db = crate::state_utils::active_database(&state)?;
    let own = registry.get().map(|runtime| runtime.node.device_pubkey());
    let now_ms = crate::sync::servers_follow::Clock::system().now_ms;
    let live = db
        .read(move |r| servers_grace_store::live_phased_out(r, own.as_ref(), now_ms))
        .await?;
    Ok(live.map(|(ends_at_ms, phased_out)| ServersGrace {
        ends_at_ms,
        nostr_relays: phased_out.nostr,
        iroh_relays: phased_out.iroh,
    }))
}

/// Ends the grace period of one relay. The command returns after this device runs on the
/// remaining relays (the follower looks once more before it returns).
#[tauri::command]
pub async fn sync_servers_end_grace(
    state: State<'_, AppState>,
    registry: State<'_, Arc<SyncRegistry>>,
    kind: ServerKind,
    url: String,
) -> Result<()> {
    state.ensure_not_published_test_vault()?;
    let _servers_guard = state.lock_sync_servers().await;
    let db = crate::state_utils::active_database(&state)?;
    let relay = url.clone();
    let ended = db
        .write(move |tx| servers_grace_store::end_relay(tx, kind.into(), &relay))
        .await?;
    if !ended {
        return Err(HaexError::InvalidInput {
            reason: "this server is not being phased out".into(),
        });
    }
    if let Some(runtime) = registry.get() {
        runtime.servers.apply_now(&runtime.node).await;
    }
    Ok(())
}
