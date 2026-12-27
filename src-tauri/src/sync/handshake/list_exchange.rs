//! Pushing and receiving device lists during a handshake.

use super::{HandshakeError, OnApplied, MAX_PUSHED_LISTS};
use crate::storage::query;
use crate::sync::device_list::{self, SignedList};
use crate::sync::replica::Replica;
use crate::sync::wire::{
    expect_frame, write_frame, ListRef, Message, Signature, HANDSHAKE_FRAME_LIMIT,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};

/// Reads pushed lists until a frame `is_end` accepts.
pub(super) async fn read_pushes_until<R: AsyncRead + Unpin>(
    recv: &mut R,
    is_end: impl Fn(&Message) -> bool,
) -> Result<(Vec<(Vec<u8>, [u8; 64])>, Message), HandshakeError> {
    let mut pushed = Vec::new();
    loop {
        match expect_frame(recv, HANDSHAKE_FRAME_LIMIT).await? {
            Message::DeviceListPush { payload, signature } if pushed.len() < MAX_PUSHED_LISTS => {
                pushed.push((payload, signature.0));
            }
            message if is_end(&message) => return Ok((pushed, message)),
            _ => {
                return Err(HandshakeError::Protocol(
                    "an unexpected message in the handshake",
                ))
            }
        }
    }
}

/// Pushes `own` with its base lists when it ranks before `their_list`.
pub(super) async fn push_if_better<W: AsyncWrite + Unpin>(
    send: &mut W,
    lists: &BTreeMap<[u8; 32], SignedList>,
    own: &ListRef,
    their_list: &ListRef,
) -> Result<(), HandshakeError> {
    if device_list::ranks_before(
        (own.generation, &own.list_hash),
        (their_list.generation, &their_list.list_hash),
    ) {
        push_lists(send, lists, own, their_list).await?;
    }
    Ok(())
}

/// Sends `own` with its base lists, oldest first, leaving out `theirs` and
/// everything before it: the peer already holds those. Fails locally,
/// without writing anything, when what is left still exceeds
/// [`MAX_PUSHED_LISTS`] (the receiving side hard-rejects that many pushes in
/// one handshake).
pub(super) async fn push_lists<W: AsyncWrite + Unpin>(
    send: &mut W,
    lists: &BTreeMap<[u8; 32], SignedList>,
    own: &ListRef,
    theirs: &ListRef,
) -> Result<(), HandshakeError> {
    let chain = device_list::ancestry(lists, &own.list_hash);
    let start = chain
        .iter()
        .position(|signed| signed.hash == theirs.list_hash)
        .map_or(0, |i| i + 1);
    let chain = &chain[start..];
    if chain.len() > MAX_PUSHED_LISTS {
        return Err(HandshakeError::Protocol("too many device lists to push"));
    }
    for signed in chain {
        let push = Message::DeviceListPush {
            payload: signed.payload.clone(),
            signature: Signature(signed.signature),
        };
        write_frame(send, &push, HANDSHAKE_FRAME_LIMIT).await?;
    }
    Ok(())
}

pub(super) fn list_ref(signed: &SignedList) -> ListRef {
    ListRef {
        generation: signed.list.generation,
        list_hash: signed.hash,
    }
}

pub(super) fn effective_ref(
    lists: &BTreeMap<[u8; 32], SignedList>,
) -> Result<ListRef, HandshakeError> {
    device_list::effective(lists)
        .map(list_ref)
        .ok_or(HandshakeError::NoDeviceList)
}

pub(super) async fn load_lists(
    replica: &Arc<Replica>,
    vault: [u8; 32],
) -> Result<BTreeMap<[u8; 32], SignedList>, HandshakeError> {
    let replica = Arc::clone(replica);
    let rows = tokio::task::spawn_blocking(move || {
        query::read(replica.db(), |r| device_list::load_all(r))
    })
    .await??;
    Ok(device_list::valid_lists(&rows, &vault))
}

/// Stores every pushed list that checks out on its own, tells `on_applied`, then re-reads the
/// valid lists; a pushed list without its base stays invalid. Storing and telling run in a task of
/// their own: a handshake that is given up in between must not leave a stored list nobody heard of,
/// since the same list pushed again changes nothing.
pub(super) async fn store_pushed(
    replica: &Arc<Replica>,
    vault: [u8; 32],
    pushed: Vec<(Vec<u8>, [u8; 64])>,
    lists: BTreeMap<[u8; 32], SignedList>,
    on_applied: &OnApplied,
) -> Result<BTreeMap<[u8; 32], SignedList>, HandshakeError> {
    let fresh: Vec<SignedList> = pushed
        .iter()
        .filter_map(|(payload, signature)| {
            match device_list::check_pushed(payload, signature, &vault) {
                Ok(signed) => Some(signed),
                Err(error) => {
                    log::warn!("sync: a pushed device list did not check out: {error}");
                    None
                }
            }
        })
        .filter(|signed| !lists.contains_key(&signed.hash))
        .collect();
    if fresh.is_empty() {
        return Ok(lists);
    }
    let writer = Arc::clone(replica);
    let on_applied = Arc::clone(on_applied);
    tokio::spawn(async move {
        tokio::task::spawn_blocking(move || {
            crate::sync::column_signer::write_and_reload(writer.db(), |tx| {
                for signed in &fresh {
                    device_list::insert(tx, signed)?;
                }
                // Spec 051 FR-010: a main device renews its business card with the new list.
                crate::contacts::card::own_card::refresh_quietly(tx);
                Ok(())
            })
        })
        .await??;
        on_applied(BTreeSet::from(["device_lists".to_owned()]));
        Ok::<_, HandshakeError>(())
    })
    .await??;
    load_lists(replica, vault).await
}
