//! What the new device says while the snapshot goes over (spec 106 FR-019, research R12,
//! contracts/wire.md): on `haex-link/2` it sends [`LinkMessage::Applied`] after every page it
//! stored, and the main device shows that, not the number of pages it handed to the connection.
//!
//! The host waits for one acknowledgement between pages, keeping both devices' progress within a
//! page. Once the transfer record is sent, the reader also consumes the final `Done`.

use tokio::io::AsyncRead;

use crate::sync::link::error::LinkError;
use crate::sync::link::status::LinkProgress;
use crate::sync::link::wire::LinkMessage;
use crate::sync::wire::{expect_value, FRAME_LIMIT};

/// Reads messages until one that is not an acknowledgement and returns it (after the transfer,
/// that is the `Done` the main device waits for). Every acknowledgement is handed to
/// `on_progress` against `plan`'s total.
///
/// An acknowledgement above the announced total, or below an earlier one, ends the link: the new
/// device cannot have stored more than it was sent, nor less than it said before.
pub(super) async fn read_until_other<R: AsyncRead + Unpin>(
    recv: &mut R,
    plan: LinkProgress,
    mut on_progress: impl FnMut(LinkProgress),
) -> Result<LinkMessage, LinkError> {
    let mut last = plan.done;
    loop {
        match expect_value(recv, FRAME_LIMIT).await? {
            LinkMessage::Applied { done } => {
                if done > plan.total {
                    return Err(LinkError::Protocol("an acknowledgement above the plan"));
                }
                if done < last {
                    return Err(LinkError::Protocol("an acknowledgement went back"));
                }
                last = done;
                on_progress(LinkProgress {
                    done,
                    total: plan.total,
                });
            }
            other => return Ok(other),
        }
    }
}

/// Reads the acknowledgement for the page just sent and checks that it is within the plan and
/// does not go backwards.
pub(super) async fn read_applied<R: AsyncRead + Unpin>(
    recv: &mut R,
    plan: LinkProgress,
    last: u64,
) -> Result<u64, LinkError> {
    match expect_value(recv, FRAME_LIMIT).await? {
        LinkMessage::Applied { done } if done <= plan.total && done >= last => Ok(done),
        LinkMessage::Applied { done } if done > plan.total => {
            Err(LinkError::Protocol("an acknowledgement above the plan"))
        }
        LinkMessage::Applied { .. } => Err(LinkError::Protocol("an acknowledgement went back")),
        LinkMessage::Abort { reason } => Err(LinkError::Aborted(reason)),
        _ => Err(LinkError::Protocol(
            "expected an acknowledgement for the page",
        )),
    }
}
