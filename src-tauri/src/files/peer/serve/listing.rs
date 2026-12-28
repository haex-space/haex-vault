//! The listing of one folder for both requests that ask for it: in one head
//! ([`Op::ListDir`](crate::files::peer::wire::Op::ListDir), the only way of an older requester) or in
//! parts ([`Op::ListDirParts`](crate::files::peer::wire::Op::ListDirParts)), which also takes a
//! folder whose entries do not fit into [`HEAD_LIMIT`].

use iroh::endpoint::SendStream;
use tokio_util::sync::CancellationToken;

use super::permit::{locate, permit};
use super::{answer, check, ops, roots, target, Peer, ServeContext};
use crate::files::peer::wire::{
    write_head, FailCode, Mode, Reply, Request, WireEntry, HEAD_LIMIT, MAX_LIST, STREAM_CANCELLED,
};

/// The most bytes of entries in one part: the head also holds its tag and its count.
const PART_ROOM: usize = HEAD_LIMIT - 16;

/// At most `max` entries of the folder `path`, after every check.
pub(super) async fn entries(
    ctx: &ServeContext,
    peer: &Peer,
    request: &Request,
    share: Option<&str>,
    path: &str,
    max: u32,
) -> Result<Vec<WireEntry>, FailCode> {
    let max = max.min(MAX_LIST) as usize;
    if peer.mode == Mode::OwnDevice && cfg!(windows) && roots::parts(path)?.is_empty() {
        permit(ctx, peer, request, None).await?;
        let mut drives = ops::drive_entries().await?;
        drives.truncate(max);
        return Ok(drives);
    }
    let at = locate(ctx, peer, request, share, path).await?;
    let hide_own = check::hides_own(peer.mode, request.caller);
    target::list(ctx, &at, max, hide_own).await
}

/// Sends `entries` in parts and then `Done`; `cancel` (a revoke, the switch) ends it.
pub(super) async fn send_parts(
    mut send: SendStream,
    entries: Vec<WireEntry>,
    cancel: &CancellationToken,
) {
    let parts = match parts_of(entries) {
        Ok(parts) => parts,
        Err(code) => return answer(send, Reply::Failed(code)).await,
    };
    let write = async {
        for part in parts {
            write_head(&mut send, &Reply::EntriesPart(part)).await?;
        }
        write_head(&mut send, &Reply::Done).await
    };
    let written = tokio::select! {
        written = write => Some(written.is_ok()),
        () = cancel.cancelled() => None,
    };
    match written {
        Some(true) => {
            let _ = send.finish();
        }
        Some(false) => {}
        None => {
            let _ = send.reset(STREAM_CANCELLED.into());
        }
    }
}

/// `entries` in runs that each fit into one head, in their order.
fn parts_of(entries: Vec<WireEntry>) -> Result<Vec<Vec<WireEntry>>, FailCode> {
    let mut parts = Vec::new();
    let (mut part, mut used) = (Vec::new(), 0);
    for entry in entries {
        let size = postcard::to_stdvec(&entry)
            .map_err(|_| FailCode::Internal)?
            .len();
        if size > PART_ROOM {
            return Err(FailCode::TooLarge);
        }
        if used + size > PART_ROOM {
            parts.push(std::mem::take(&mut part));
            used = 0;
        }
        used += size;
        part.push(entry);
    }
    if !part.is_empty() {
        parts.push(part);
    }
    Ok(parts)
}

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;
