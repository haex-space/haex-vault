//! The trust anchor of a link (spec 118, FR-016, contracts/link-trust.md).
//!
//! A new device holds no device list yet, so it would know no signer of the changes its snapshot
//! carries and hold every page. Both sides have proved the link code before the snapshot starts,
//! and the connection ends at the endpoint those proofs bind. So right after the accepted decision,
//! and right after `ResumeAccept` on a continuation, the main device sends the vault's identity key
//! and every valid device list. The new device checks the lists against that key, trusts the
//! devices of the effective one, and later refuses a snapshot that names another vault key.

use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite};

use crate::storage::query;
use crate::sync::column_signer::DeviceSigner;
use crate::sync::device_list::{self, StoredList};
use crate::sync::keys;
use crate::sync::link::error::LinkError;
use crate::sync::link::wire::{read_message, AbortReason, LinkMessage};
use crate::sync::replica::Replica;
use crate::sync::wire::{write_value, FRAME_LIMIT};

/// The `Trust` message of the main device: its vault key and every device list that key signed.
pub(super) async fn trust_message(replica: &Arc<Replica>) -> Result<LinkMessage, LinkError> {
    let replica = Arc::clone(replica);
    let (vault, lists) = tokio::task::spawn_blocking(move || {
        query::read(replica.db(), |r| {
            let vault = keys::vault_pubkey(r)?;
            Ok((vault, device_list::load_all(r)?))
        })
    })
    .await??;
    let vault = vault.ok_or_else(|| LinkError::List("this vault has no identity yet".into()))?;
    let lists: Vec<StoredList> = lists
        .into_iter()
        .filter(|list| list.check(&vault).is_ok())
        .collect();
    Ok(LinkMessage::Trust {
        vault_pubkey: vault,
        lists,
    })
}

/// Sends [`trust_message`].
pub(super) async fn send_trust<W: AsyncWrite + Unpin + Send>(
    send: &mut W,
    replica: &Arc<Replica>,
) -> Result<(), LinkError> {
    let message = trust_message(replica).await?;
    write_value(send, &message, FRAME_LIMIT).await?;
    Ok(())
}

/// Receives the main device's `Trust` message and hands the signers of its effective list to this
/// vault's provider before the first page. Returns the vault key the snapshot must carry. Without
/// a valid list the link ends with [`AbortReason::Incompatible`].
pub(super) async fn receive_trust<W, R>(
    send: &mut W,
    recv: &mut R,
    replica: &Arc<Replica>,
) -> Result<[u8; 32], LinkError>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncRead + Unpin + Send,
{
    let (vault, lists) = match read_message(recv, FRAME_LIMIT).await? {
        LinkMessage::Trust {
            vault_pubkey,
            lists,
        } => (vault_pubkey, lists),
        LinkMessage::Abort { reason } => return Err(LinkError::Aborted(reason)),
        _ => return Err(LinkError::Protocol("expected the vault's device lists")),
    };
    let signer = DeviceSigner::of(replica.db())
        .ok_or_else(|| LinkError::List("this vault has no signature provider".into()))?;
    let changed = match signer.trust_lists(&vault, &lists) {
        Ok(changed) => changed,
        Err(_) => {
            let abort = LinkMessage::Abort {
                reason: AbortReason::Incompatible,
            };
            if let Err(error) = write_value(send, &abort, FRAME_LIMIT).await {
                log::info!("sync: the abort of a link did not reach the main device: {error}");
            }
            return Err(LinkError::List(
                "the main device sent no device list its vault key signed".into(),
            ));
        }
    };
    if changed {
        let replica = Arc::clone(replica);
        tokio::task::spawn_blocking(move || replica.db().retry_held()).await??;
    }
    Ok(vault)
}

#[cfg(test)]
#[path = "trust_tests.rs"]
mod tests;
