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
use crate::sync::column_signer::{DeviceSigner, TrustListError};
use crate::sync::device_list::{self, StoredList};
use crate::sync::keys;
use crate::sync::link::error::LinkError;
use crate::sync::link::wire::{read_message, AbortReason, LinkMessage};
use crate::sync::replica::Replica;
use crate::sync::wire::{write_value, FRAME_LIMIT};

/// Keep each trust frame small so a stopped reader cannot hold a link task on a huge write.
const TRUST_CHUNK_SIZE: usize = 64 * 1024;

/// The most bytes the device-list history may add up to, on the sender and on the receiver. The
/// timeout of a frame restarts with each chunk, so without a total a peer that proved the link
/// code could grow the receiver's buffer for as long as it kept sending. Far above the history of
/// any real vault, and apart from [`FRAME_LIMIT`], so multi-frame histories still work.
const MAX_TRUST_HISTORY: usize = 64 * 1024 * 1024;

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
    let LinkMessage::Trust {
        vault_pubkey,
        lists,
    } = trust_message(replica).await?
    else {
        unreachable!("trust_message returns a Trust message")
    };
    let bytes = postcard::to_stdvec(&lists).map_err(|error| {
        LinkError::List(format!("could not encode the device-list history: {error}"))
    })?;
    let message = LinkMessage::Trust {
        vault_pubkey,
        lists,
    };
    let message_size = postcard::to_stdvec(&message)
        .map_err(|error| {
            LinkError::List(format!("could not encode the device-list history: {error}"))
        })?
        .len();
    if message_size <= FRAME_LIMIT {
        write_value(send, &message, FRAME_LIMIT).await?;
        return Ok(());
    }
    if bytes.len() > MAX_TRUST_HISTORY {
        return Err(LinkError::List(format!(
            "the device-list history of {} bytes exceeds the limit of {MAX_TRUST_HISTORY} bytes",
            bytes.len()
        )));
    }
    let chunks = bytes.chunks(TRUST_CHUNK_SIZE);
    let count = chunks.len();
    if count == 0 {
        write_value(
            send,
            &LinkMessage::TrustChunk {
                vault_pubkey,
                bytes: Vec::new(),
                complete: true,
            },
            FRAME_LIMIT,
        )
        .await?;
    } else {
        for (index, chunk) in bytes.chunks(TRUST_CHUNK_SIZE).enumerate() {
            write_value(
                send,
                &LinkMessage::TrustChunk {
                    vault_pubkey,
                    bytes: chunk.to_vec(),
                    complete: index + 1 == count,
                },
                FRAME_LIMIT,
            )
            .await?;
        }
    }
    Ok(())
}

/// Reads the `Trust` message, or the chunks that make it up, and holds the history to `limit`
/// bytes in total.
async fn read_trust<R: AsyncRead + Unpin + Send>(
    recv: &mut R,
    limit: usize,
) -> Result<([u8; 32], Vec<StoredList>), LinkError> {
    let first = read_message(recv, FRAME_LIMIT).await?;
    match first {
        LinkMessage::Trust {
            vault_pubkey,
            lists,
        } => Ok((vault_pubkey, lists)),
        LinkMessage::TrustChunk {
            vault_pubkey,
            bytes,
            complete,
        } => {
            let mut archive = bytes;
            if archive.is_empty()
                || archive.len() > TRUST_CHUNK_SIZE
                || (!complete && archive.len() != TRUST_CHUNK_SIZE)
            {
                return Err(LinkError::Protocol("invalid device-list history chunk"));
            }
            let mut complete = complete;
            while !complete {
                match read_message(recv, FRAME_LIMIT).await? {
                    LinkMessage::TrustChunk {
                        vault_pubkey: next_vault,
                        bytes,
                        complete: final_chunk,
                    } => {
                        if next_vault != vault_pubkey {
                            return Err(LinkError::Protocol(
                                "device-list history changed vault identity",
                            ));
                        }
                        if bytes.is_empty()
                            || bytes.len() > TRUST_CHUNK_SIZE
                            || (!final_chunk && bytes.len() != TRUST_CHUNK_SIZE)
                        {
                            return Err(LinkError::Protocol("invalid device-list history chunk"));
                        }
                        if archive.len().saturating_add(bytes.len()) > limit {
                            return Err(LinkError::Protocol("device-list history too large"));
                        }
                        archive.extend_from_slice(&bytes);
                        complete = final_chunk;
                    }
                    LinkMessage::Abort { reason } => return Err(LinkError::Aborted(reason)),
                    _ => return Err(LinkError::Protocol("expected a device-list history chunk")),
                }
            }
            let lists = postcard::from_bytes(&archive)
                .map_err(|_| LinkError::Protocol("invalid device-list history"))?;
            Ok((vault_pubkey, lists))
        }
        LinkMessage::Abort { reason } => Err(LinkError::Aborted(reason)),
        _ => Err(LinkError::Protocol("expected the vault's device lists")),
    }
}

/// What the main device's `Trust` message named: the vault key the snapshot must carry, and the
/// device lists that key signed. The lists are kept for the end of the link: a snapshot may leave
/// one out (a page group that was refused or held), and the new list is only valid with the whole
/// chain of its base lists beside it.
#[derive(Debug)]
pub(super) struct Trusted {
    pub(super) vault: [u8; 32],
    pub(super) lists: Vec<StoredList>,
}

impl Trusted {
    /// Stores the lists the main device named, each after its own check against `vault`. They are
    /// signed by the vault key the link trusts, so they stand on their own, and the new list needs
    /// its whole chain of base lists: a snapshot that left one out would make it invalid and end
    /// the link after its last page. A list the snapshot brought stays as it is.
    pub(super) fn store_lists(
        &self,
        tx: &mut haex_crdt::CrdtTransaction<'_>,
        vault: &[u8; 32],
    ) -> haex_crdt::Result<()> {
        for list in &self.lists {
            if let Ok(listed) = list.check(vault) {
                device_list::insert(tx, &listed)?;
            }
        }
        Ok(())
    }
}

/// Receives the main device's `Trust` message and hands the signers of its effective list to this
/// vault's provider before the first page. Returns what it named. Without a valid list the link
/// ends with [`AbortReason::Incompatible`].
pub(super) async fn receive_trust<W, R>(
    send: &mut W,
    recv: &mut R,
    replica: &Arc<Replica>,
) -> Result<Trusted, LinkError>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncRead + Unpin + Send,
{
    let (vault, lists) = read_trust(recv, MAX_TRUST_HISTORY).await?;
    let signer = DeviceSigner::of(replica.db())
        .map_err(|error| {
            LinkError::List(format!("the local signer state is unavailable: {error}"))
        })?
        .ok_or_else(|| LinkError::List("this vault has no signature provider".into()))?;
    match signer.trust_lists(&vault, &lists) {
        Ok(_) => {}
        Err(TrustListError::NoValidList(_)) => {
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
        Err(TrustListError::LockPoisoned(error)) => {
            return Err(LinkError::List(format!(
                "the local signer state is unavailable: {error}"
            )));
        }
    };
    let replica = Arc::clone(replica);
    tokio::task::spawn_blocking(move || crate::sync::column_signer::retry_pending(replica.db()))
        .await??;
    Ok(Trusted { vault, lists })
}

#[cfg(test)]
#[path = "trust_tests.rs"]
mod tests;
