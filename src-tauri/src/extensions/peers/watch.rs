//! Ends channels whose ground went away while they were open (research R11, R12; FR-008,
//! FR-034): the permission `peers` of their extension, once it is denied or a grant of it is
//! withdrawn, or the other vault, now blocked or no longer a contact. It follows the vault's
//! changes like the registry does; a subscriber that fell behind checks everything.
//!
//! The other ways an extension stops (its last frame closed, disabled or removed here or on
//! another device) end its channels where the host ends its shells (`PeerState::end_all`).

use std::collections::BTreeSet;
use std::sync::Arc;

use tauri::{AppHandle, Runtime};
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use super::{permission_decision, FEATURE};
use crate::contacts::service::{Caller, ContactsService, VaultCard};
use crate::extensions::host::ExtensionHost;
use crate::extensions::permissions::store::{candidates, extensions_with, TABLES};
use crate::extensions::permissions::{Permission, PermissionKind};
use crate::state::AppState;
use crate::storage::wm_session_commands::current_device_uuid;
use crate::sync::foreign_auth::{Trust, Verified};
use crate::vault_gate::VaultDb;

/// The address book tables whose change can take a vault's ground away.
const CONTACT_TABLES: [&str; 2] = ["haex_contacts_blocked_vaults", "haex_contacts_cards"];

/// What a change asks to check again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recheck {
    pub permissions: bool,
    pub contacts: bool,
}

impl Recheck {
    pub const ALL: Recheck = Recheck {
        permissions: true,
        contacts: true,
    };

    fn of(tables: &[String]) -> Self {
        let touched = |names: &[&str]| tables.iter().any(|t| names.contains(&t.as_str()));
        Self {
            permissions: touched(&TABLES),
            contacts: touched(&CONTACT_TABLES),
        }
    }

    fn any(self) -> bool {
        self.permissions || self.contacts
    }
}

/// Follows the vault session `state` just published until it ends. A failure to start is logged;
/// the bridge still checks the permission on every call.
pub fn start_for_active_instance<R: Runtime>(app: &AppHandle<R>, state: &AppState) {
    let db = match state.database() {
        Ok(db) => db,
        Err(error) => {
            log::warn!("peers: no open vault, channels are not watched: {error}");
            return;
        }
    };
    let device = match current_device_uuid(app, &db) {
        Ok(device) => device,
        Err(error) => {
            log::warn!("peers: this device is unknown, channels are not watched: {error}");
            return;
        }
    };
    let mut changes = state.vault_changes().subscribe();
    let host = state.extensions();
    let token = state.gate().token();
    let watch = async move {
        // Notes what is granted now, so a later withdrawal is told from "never decided".
        recheck(&db, &host, device, Recheck::ALL).await;
        loop {
            let due = tokio::select! {
                () = token.cancelled() => return,
                received = changes.recv() => match received {
                    Ok(tables) => Recheck::of(&tables),
                    Err(RecvError::Lagged(_)) => Recheck::ALL,
                    Err(RecvError::Closed) => return,
                },
            };
            if due.any() {
                recheck(&db, &host, device, due).await;
            }
        }
    };
    if let Err(error) = state.gate().spawn(watch) {
        log::warn!("peers: watching the channels did not start: {error}");
    }
}

/// Ends what lost its ground among the open channels of `host` on `device`. A failed read ends
/// nothing; the next change or bridge call checks again.
pub async fn recheck(db: &VaultDb, host: &Arc<ExtensionHost>, device: Uuid, due: Recheck) {
    if due.permissions {
        recheck_permissions(db, host, device).await;
    }
    if due.contacts {
        let contacts = ContactsService::new(db.clone());
        for (channel_id, remote) in host.peers.remotes() {
            match grounded(&contacts, &remote).await {
                Some(true) => {}
                Some(false) => host.peers.end_where(|channel| channel.id == channel_id),
                None => return,
            }
        }
        // An invitation that waits for an answer needs the same ground as the channel it would
        // become.
        for (invite, remote) in host.peers.invitation_remotes() {
            match grounded(&contacts, &remote).await {
                Some(true) => {}
                Some(false) => host.peers.end_invitation(invite),
                None => return,
            }
        }
    }
}

/// Whether the other side still stands where it was admitted: a contact whose card is still on
/// the same contact and whose vault is not blocked. `None` when the address book could not be
/// read.
async fn grounded(contacts: &ContactsService, remote: &Verified) -> Option<bool> {
    let caller = Caller::Internal { feature: FEATURE };
    let card = match contacts.card_of_vault(&caller, remote.vault).await {
        Ok(card) => card,
        Err(error) => {
            log::warn!("peers: the address book could not be read: {error}");
            return None;
        }
    };
    Some(match (&remote.trust, card) {
        (_, VaultCard::Blocked) => false,
        (
            Trust::Contact { contact_id, .. },
            VaultCard::Stored {
                contact_id: now, ..
            },
        ) => *contact_id == now,
        (Trust::Contact { .. }, VaultCard::Unknown) => false,
        (Trust::OwnVault | Trust::Unverified, _) => true,
    })
}

async fn recheck_permissions(db: &VaultDb, host: &ExtensionHost, device: Uuid) {
    let stored = db
        .read(|q| extensions_with(q, PermissionKind::Peers).map_err(Into::into))
        .await;
    for extension_id in concerned(host, stored) {
        let grants = db
            .read(move |q| {
                candidates(q, extension_id, PermissionKind::Peers, device).map_err(Into::into)
            })
            .await;
        judge(host, extension_id, device, grants);
    }
}

/// [`recheck`] of the permissions for a caller that just changed one: a decision held in memory
/// has no change report, and a call made right after a removal must already find the channels
/// gone.
pub fn end_revoked(db: &VaultDb, host: &ExtensionHost, device: Uuid) {
    let stored =
        db.read_blocking(|q| extensions_with(q, PermissionKind::Peers).map_err(Into::into));
    for extension_id in concerned(host, stored) {
        let grants = db.read_blocking(|q| {
            candidates(q, extension_id, PermissionKind::Peers, device).map_err(Into::into)
        });
        judge(host, extension_id, device, grants);
    }
}

/// The extensions whose permission matters: something of them is open, a grant of them was seen,
/// or a stored row names `peers`.
fn concerned(host: &ExtensionHost, stored: crate::error::Result<Vec<Uuid>>) -> BTreeSet<Uuid> {
    let mut extensions = host.peers.extensions();
    extensions.extend(host.peers.granted());
    extensions.extend(host.permissions.held_extensions(PermissionKind::Peers));
    match stored {
        Ok(stored) => extensions.extend(stored),
        Err(error) => log::warn!("peers: the permissions could not be read: {error}"),
    }
    extensions
}

/// Ends everything of `extension_id` if `peers`/`connect` on `*` is denied, remembered or held
/// for the session, or was granted and no longer is. A permission nobody has decided is neither:
/// a channel that an invitation opened for such an extension stays, and the bridge asks when the
/// extension first uses it.
fn judge(
    host: &ExtensionHost,
    extension_id: Uuid,
    device: Uuid,
    stored: crate::error::Result<Vec<Permission>>,
) {
    let mut grants = match stored {
        Ok(grants) => grants,
        Err(error) => {
            log::warn!("peers: a permission could not be read: {error}");
            return;
        }
    };
    grants.extend(
        host.permissions
            .temporary(extension_id, PermissionKind::Peers),
    );
    if host
        .peers
        .lost_permission(extension_id, permission_decision(&grants, device))
    {
        host.peers.end_all(extension_id);
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
