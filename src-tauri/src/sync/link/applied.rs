//! What the new device says while the snapshot goes over (spec 106 FR-019, research R12,
//! contracts/wire.md): on `haex-link/2` it sends [`LinkMessage::Applied`] after every page it
//! stored, and the main device shows that, not the number of pages it handed to the connection.
//!
//! The host waits for one acknowledgement between pages, keeping both devices' progress within a
//! page. Once the transfer record is sent, the reader also consumes the final `Done`.

use tokio::io::{AsyncRead, AsyncWrite};

use crate::sync::change::PAGE_BUDGET;
use crate::sync::link::error::LinkError;
use crate::sync::link::status::LinkProgress;
use crate::sync::link::wire::{read_message, LinkMessage};
use crate::sync::wire::{write_value, FRAME_LIMIT};

/// Reads messages until one that is not an acknowledgement and returns it (after the transfer,
/// that is the `Done` the main device waits for). Every acknowledgement is handed to
/// `on_progress` against `plan`'s total.
///
/// An acknowledgement above the announced total, or below an earlier one, ends the link: the new
/// device cannot have stored more than it was sent, nor less than it said before.
pub(super) async fn read_until_other<R: AsyncRead + Unpin>(
    recv: &mut R,
    plan: LinkProgress,
    link_id: [u8; 32],
    mut on_progress: impl FnMut([u8; 32], LinkProgress),
) -> Result<LinkMessage, LinkError> {
    let mut last = plan.done;
    loop {
        match read_message(recv, FRAME_LIMIT).await? {
            LinkMessage::Applied { done, .. } => {
                if done > plan.total {
                    return Err(LinkError::Protocol("an acknowledgement above the plan"));
                }
                if done < last {
                    return Err(LinkError::Protocol("an acknowledgement went back"));
                }
                last = done;
                on_progress(
                    link_id,
                    LinkProgress {
                        done,
                        total: plan.total,
                    },
                );
            }
            other => return Ok(other),
        }
    }
}

/// Reads progress acknowledgements for the page just sent. Each value advances by at most one page,
/// and the new device waits for the main device to confirm it before reporting another value.
pub(super) async fn read_page<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    recv: &mut R,
    send: &mut W,
    plan: LinkProgress,
    link_id: [u8; 32],
    last: u64,
    mut on_progress: impl FnMut([u8; 32], LinkProgress),
) -> Result<u64, LinkError> {
    let mut last = last;
    loop {
        match read_message(recv, FRAME_LIMIT).await? {
            LinkMessage::Applied { done, page_done } => {
                if done > plan.total {
                    return Err(LinkError::Protocol("an acknowledgement above the plan"));
                }
                if done < last {
                    return Err(LinkError::Protocol("an acknowledgement went back"));
                }
                if done - last > PAGE_BUDGET as u64 {
                    return Err(LinkError::Protocol(
                        "an acknowledgement advanced by more than one page",
                    ));
                }
                last = done;
                on_progress(
                    link_id,
                    LinkProgress {
                        done,
                        total: plan.total,
                    },
                );
                write_value(send, &LinkMessage::AppliedAck { done }, FRAME_LIMIT).await?;
                if page_done {
                    return Ok(done);
                }
            }
            LinkMessage::Abort { reason } => return Err(LinkError::Aborted(reason)),
            _ => {
                return Err(LinkError::Protocol(
                    "expected an acknowledgement for the page",
                ));
            }
        }
    }
}
