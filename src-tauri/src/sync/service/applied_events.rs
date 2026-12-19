//! The callback that tells the rest of the app what a received page changed.

use crate::sync::events::{self, SYNC_DEVICES_CHANGED};
use crate::sync::keys::DeviceKeys;
use crate::sync::replica::Replica;
use std::sync::Arc;
use tauri::{AppHandle, Runtime};
use tokio::sync::Notify;

/// Builds the closure [`SyncNode::bind`] calls after applying a pull: merges device lists of one
/// generation on a main device (FR-043), finishes join records when a remote device-list update
/// is evidence of host publication and tells the device view when the device list changed.
/// Announcing the changed data to the frontend is not its job: `crate::vault_events` does that
/// for every writer (FR-032). `commits` is the vault's commit signal; a merged list is written
/// behind `VaultDb`, so the sink raises it as a commit would.
pub(super) fn applied_event_sink<R: Runtime>(
    app: AppHandle<R>,
    replica: Arc<Replica>,
    keys: DeviceKeys,
    vault: [u8; 32],
    changed: Arc<tokio::sync::watch::Sender<u64>>,
    servers_wake: Arc<Notify>,
    commits: Arc<Notify>,
) -> Arc<dyn Fn(std::collections::BTreeSet<String>) + Send + Sync> {
    Arc::new(move |tables| {
        // A server list that arrived by sync applies to the running endpoint and presence (spec 105);
        // a new device list changes who has to confirm it.
        if tables.contains("preferences") || tables.contains("device_lists") {
            servers_wake.notify_one();
        }
        // The writes below are counted with the vault's close (`Replica::hold`), taken before their
        // task starts so the drain cannot end in between; once the close has started they are
        // skipped.
        if tables.contains("device_lists") {
            changed.send_modify(|n| *n = n.wrapping_add(1));
        }
        if let Some(Ok(held)) = tables.contains("device_lists").then(|| replica.hold()) {
            let replica = Arc::clone(&replica);
            let keys = keys.clone();
            let (app, commits) = (app.clone(), Arc::clone(&commits));
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
                .unwrap_or(0);
            tokio::spawn(async move {
                match tokio::task::spawn_blocking(move || {
                    let _held = held;
                    let (replica, keys) = (replica, keys);
                    let now_ms = u64::try_from(now).unwrap_or(0);
                    match crate::sync::list_merge::merge_forks(&replica, &keys, vault, now_ms) {
                        Ok(true) => {
                            commits.notify_one();
                            events::emit(&app, SYNC_DEVICES_CHANGED, ());
                        }
                        Ok(false) => {}
                        Err(error) => log::warn!("sync: merging device lists failed: {error}"),
                    }
                    crate::sync::link::host::drop_listed(&replica, vault)?;
                    crate::sync::link::join::finish_pending_after_host_publication(
                        &replica, &keys, vault, now,
                    )
                })
                .await
                {
                    Ok(Ok(_)) => {}
                    Ok(Err(error)) => {
                        log::warn!("sync: finishing published join links failed: {error}")
                    }
                    Err(error) => {
                        log::warn!("sync: finishing published join links did not run: {error}")
                    }
                }
            });
        }
        // Requests to join and the list they are measured against meet here: the same merged set
        // ends in the same state on every device (R20).
        let sweep = tables.contains("device_lists") || tables.contains("admission_requests");
        if let Some(Ok(held)) = sweep.then(|| replica.hold()) {
            let replica = Arc::clone(&replica);
            tokio::spawn(async move {
                let now = u64::try_from(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0),
                )
                .unwrap_or(0);
                match tokio::task::spawn_blocking(move || {
                    let _held = held;
                    let replica = replica;
                    crate::sync::admission::sweep_now(&replica, now)
                })
                .await
                {
                    Ok(Ok(_)) => {}
                    Ok(Err(error)) => {
                        log::warn!("sync: sweeping admission requests failed: {error}")
                    }
                    Err(error) => {
                        log::warn!("sync: sweeping admission requests did not run: {error}")
                    }
                }
            });
        }
        // A name, the device list, a request to join or who belongs to the vault changed: the
        // device view reloads.
        if tables.contains("known_devices")
            || tables.contains("device_lists")
            || tables.contains("admission_requests")
        {
            events::emit(&app, SYNC_DEVICES_CHANGED, ());
        }
    })
}
