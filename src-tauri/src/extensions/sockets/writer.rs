//! The writer task of an open connection (spec 123 research R10): sends what the extension
//! queued, pings so a connection that is gone is noticed (FR-023), and puts the close frame on
//! the wire when the connection ends.

use std::sync::{Arc, PoisonError};

use futures::stream::SplitSink;
use futures::SinkExt;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::{Bytes, Message};

use super::connection::{Run, Ws};
use super::limits::CLOSE_WAIT;

/// The writer task: sends what the extension queued, then the close frame. Whatever way it ends,
/// the reader is told.
pub(super) async fn write(
    run: Arc<Run>,
    mut sink: SplitSink<Ws, Message>,
    mut queued: mpsc::Receiver<Message>,
) {
    let closed = send_until_closed(&run, &mut sink, &mut queued).await;
    run.shared.writer_done.cancel();
    if closed {
        // The peer's close was answered by the library; keep the sink until the reader read the
        // peer's answer to ours.
        let _ = tokio::time::timeout(CLOSE_WAIT, run.shared.done.cancelled()).await;
    }
}

/// The peer closed first: the library queued its answer to the close frame, which this puts on
/// the wire.
async fn answered(sink: &mut SplitSink<Ws, Message>) -> bool {
    let _ = tokio::time::timeout(CLOSE_WAIT, sink.flush()).await;
    false
}

/// Whether this side ends the connection. An end also closes the queue and lets the reader
/// finish, and it can come after the writer's loop looked at `closing` in the same pass: then the
/// closed queue is not the peer's doing, and the next pass sends the close frame.
fn ended_meanwhile(run: &Run) -> bool {
    run.shared.closing.is_cancelled()
}

/// Sends the queued messages until the connection closes, then what is still queued and the
/// close frame under one deadline. `true` when the close frame went out.
async fn send_until_closed(
    run: &Run,
    sink: &mut SplitSink<Ws, Message>,
    queued: &mut mpsc::Receiver<Message>,
) -> bool {
    // The host pings; the answer is read by the reader.
    let every = run.timing.ping_every;
    let mut ping = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let deadline = 'writer: loop {
        tokio::select! {
            biased;
            () = run.shared.discard_buffered.cancelled() => return false,
            () = run.shared.closing.cancelled() => {
                let deadline = Some(
                    *run.shared.close_deadline.lock().unwrap_or_else(PoisonError::into_inner)
                        .get_or_insert_with(|| tokio::time::Instant::now() + CLOSE_WAIT)
                );
                break deadline;
            }
            () = run.shared.done.cancelled() => {
                if ended_meanwhile(run) {
                    continue;
                }
                return answered(sink).await;
            }
            next = async {
                tokio::select! {
                    _ = ping.tick() => Some(Message::Ping(Bytes::new())),
                    next = queued.recv() => next,
                }
            } => {
                let Some(message) = next else {
                    if ended_meanwhile(run) {
                        continue;
                    }
                    return answered(sink).await;
                };
                let mut sending = Box::pin(sink.send(message));
                let sent = tokio::select! {
                    () = run.shared.discard_buffered.cancelled() => return false,
                    sent = &mut sending => sent,
                    // Keep the send future alive so a close cannot silently drop this message.
                    () = run.shared.closing.cancelled() => {
                        let until = *run.shared.close_deadline.lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .get_or_insert_with(|| tokio::time::Instant::now() + CLOSE_WAIT);
                        if !run.shared.is_live() {
                            break 'writer Some(until);
                        }
                        tokio::select! {
                            sent = tokio::time::timeout_at(until, &mut sending) => {
                                match sent {
                                    Ok(sent) => sent,
                                    Err(_) => return false,
                                }
                            }
                            () = run.shared.done.cancelled() => return false,
                        }
                    },
                    // The reader is done: a send the peer does not take must not hold the
                    // connection open.
                    () = run.shared.done.cancelled() => return false,
                };
                if sent.is_err() {
                    // A reader waiting for room in the window would not notice.
                    run.shared.broken.cancel();
                    return false;
                }
                if run.shared.closing.is_cancelled() {
                    let deadline = Some(
                        *run.shared.close_deadline.lock().unwrap_or_else(PoisonError::into_inner)
                            .get_or_insert_with(|| tokio::time::Instant::now() + CLOSE_WAIT)
                    );
                    break 'writer deadline;
                }
            }
        }
    };
    let deadline = deadline.unwrap_or_else(|| {
        run.shared
            .close_deadline
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .unwrap_or_else(|| tokio::time::Instant::now() + CLOSE_WAIT)
    });
    // The socket's grant was withdrawn. Do not flush the sink: a cancelled send may already have
    // buffered application bytes inside it.
    if run.shared.discard_buffered.is_cancelled() {
        return false;
    }
    // What the extension queued before it closed still goes out; after an end it does not.
    while run.shared.is_live() {
        let Ok(message) = queued.try_recv() else {
            break;
        };
        let sent = tokio::select! {
            () = run.shared.discard_buffered.cancelled() => return false,
            sent = tokio::time::timeout_at(deadline, sink.send(message)) => sent,
        };
        if sent.map_or(true, |r| r.is_err()) {
            return false;
        }
    }
    if run.shared.discard_buffered.is_cancelled() {
        return false;
    }
    let (code, reason) = run.shared.close_frame();
    let frame = CloseFrame {
        code: CloseCode::from(code),
        reason: reason.into(),
    };
    let sent = tokio::select! {
        () = run.shared.discard_buffered.cancelled() => return false,
        sent = tokio::time::timeout_at(deadline, sink.send(Message::Close(Some(frame)))) => sent,
    };
    let flushed = tokio::select! {
        () = run.shared.discard_buffered.cancelled() => return false,
        flushed = tokio::time::timeout_at(deadline, sink.flush()) => flushed,
    };
    sent.is_ok_and(|r| r.is_ok()) && flushed.is_ok_and(|r| r.is_ok())
}
