//! The checks before a request runs (spec 056 FR-004, FR-005, FR-007): what holds now for the
//! connection's device, the share it names, the path and haex-vault's own places.

use std::sync::Arc;

use super::roots;
use super::storage::{self, InStorage};
use super::target::Target;
use super::{check, ops, Peer, ServeContext};
use crate::files::encrypted::device::has_raw_part;
use crate::files::local;
use crate::files::peer::handshake;
use crate::files::peer::wire::{FailCode, Mode, Request};
use crate::files::share::store::{self, FileShareRow};
use crate::files::share::{device_access, served, FileShareLevel};
use crate::files::SourceRef;
use crate::remote_storage::local_fs::{error_of, resolve};
use crate::remote_storage::StorageError;
use crate::sync::device_list;

/// Checks a request about the upload `upload_id` again, with the root and path it began with.
pub(super) async fn again(
    ctx: &ServeContext,
    peer: &Peer,
    request: &Request,
    upload_id: &str,
) -> Result<(), FailCode> {
    let upload = peer.uploads.get(upload_id).ok_or(FailCode::NotFound)?;
    let checked = locate(ctx, peer, request, upload.share.as_deref(), &upload.path)
        .await
        .map(|_| ());
    if checked == Err(FailCode::Refused) {
        // No longer allowed (FR-024): what was sent so far goes.
        let _ = peer.uploads.abort(ctx, upload_id).await;
    }
    checked
}

/// Checks `request` against what holds now (FR-005) and returns the share it names with the level
/// of the asking vault.
pub(super) async fn permit(
    ctx: &ServeContext,
    peer: &Peer,
    request: &Request,
    share: Option<&str>,
) -> Result<Option<(FileShareRow, FileShareLevel)>, FailCode> {
    if !still_listed(ctx, peer).await {
        return Err(FailCode::Refused);
    }
    let grant = match peer.mode {
        Mode::OwnDevice => {
            let on = ctx
                .db
                .read(|q| Ok(device_access::enabled(q)?))
                .await
                .map_err(|_| FailCode::Internal)?;
            if !on {
                return Err(FailCode::Refused);
            }
            None
        }
        Mode::AccessOff => None,
        Mode::Contact => match share {
            Some(id) => grant_of(ctx, peer.vault, id).await?,
            None => None,
        },
    };
    check::allowed(
        peer.mode,
        &request.op,
        grant.as_ref().map(|(row, level)| (row, *level)),
    )?;
    Ok(grant)
}

/// Whether the device of this connection may still be served: a connection is admitted once, at
/// its handshake, and a removal this device learns of later has to reach it too (FR-005). An own
/// device is on the effective list with its endpoint; a contact still has a card, none newer than
/// the list it showed.
pub(super) async fn still_listed(ctx: &ServeContext, peer: &Peer) -> bool {
    if peer.mode == Mode::Contact {
        return handshake::card_allows(&ctx.db, peer.vault, peer.list_generation).await;
    }
    let device = (peer.device_pubkey, peer.endpoint_id);
    ctx.db
        .read(move |q| Ok(device_list::effective_devices(q)?.contains(&device)))
        .await
        .unwrap_or(false)
}

/// The share `id` if this device serves it and `vault` holds a grant in it.
pub(super) async fn grant_of(
    ctx: &ServeContext,
    vault: [u8; 32],
    id: &str,
) -> Result<Option<(FileShareRow, FileShareLevel)>, FailCode> {
    let (id, device, vault) = (
        id.to_owned(),
        ctx.device.clone(),
        crate::sync::keys::hex(&vault),
    );
    ctx.db
        .read(move |q| {
            let Some(row) = store::get_share(q, &id)? else {
                return Ok(None);
            };
            if row.vault_device_uuid != device {
                return Ok(None);
            }
            Ok(store::grant_for(q, &id, &vault)?.map(|level| (row, level)))
        })
        .await
        .map_err(|_| FailCode::Internal)
}

/// The target of `path` after every check: the request may run, the path stays in its root,
/// haex-vault's own places are kept as FR-007 says, and on the device no path reaches the raw
/// directory of an encrypted folder. A share of a storage leads into it (T081).
pub(super) async fn locate(
    ctx: &ServeContext,
    peer: &Peer,
    request: &Request,
    share: Option<&str>,
    path: &str,
) -> Result<Target, FailCode> {
    let grant = permit(ctx, peer, request, share).await?;
    let at = match (peer.mode, &grant) {
        (Mode::OwnDevice, None) => roots::on_device(path)?,
        (Mode::Contact, Some((row, _))) => match &row.source {
            SourceRef::Device => roots::in_share(row, path)?,
            SourceRef::Storage { storage_id } => {
                let at = roots::in_storage(row, path)?;
                check::at_root(&request.op, &at.key)?;
                let files = storage::open(ctx, storage_id).await?;
                return Ok(Target::Storage(Box::new(InStorage {
                    files: Arc::new(files),
                    at,
                    share: row.clone(),
                })));
            }
        },
        _ => return Err(FailCode::Refused),
    };
    check::at_root(&request.op, &at.key)?;
    // Inside its root, links resolved; a new name resolves to where it would be. Both read the
    // file system, so they run off the async threads.
    let writes = request.op.writes();
    let (root, key, path, places) = (at.root.clone(), at.key.clone(), at.path(), ctx.own.clone());
    // A link left where the shared folder or file was may not lead the share elsewhere (FR-022).
    let shared = match &grant {
        Some((row, _)) => Some(roots::on_device(&row.path)?.path()),
        None => None,
    };
    let resolved = tokio::task::spawn_blocking(move || {
        if let Some(shared) = shared {
            if !roots::unmoved(&shared).map_err(error_of)? {
                return Err(StorageError::NotFound);
            }
        }
        // Long names, so another spelling (a Windows short name) reaches no own place (FR-006).
        let real =
            local::resolve(&resolve(&root, &key)?).map_err(|_| StorageError::AccessDenied)?;
        let raw = has_raw_part(&path) || has_raw_part(&real);
        let own = places.touches(&real, writes) || places.contains_resolved(&path);
        Ok::<_, StorageError>((raw, own))
    })
    .await
    .map_err(|_| FailCode::Internal)?
    .map_err(ops::fail_of);
    if let Some((row, _)) = &grant {
        served::note_source(&ctx.db, row, resolved.is_ok()).await;
    }
    let (raw, own) = resolved?;
    if raw {
        // Nobody else reads or changes an encrypted folder's objects (spec 048 FR-050).
        return Err(FailCode::Refused);
    }
    check::own_data(peer.mode, request.caller, writes, own)?;
    Ok(Target::Device(at))
}

#[cfg(test)]
#[path = "raw_tests.rs"]
mod tests;
