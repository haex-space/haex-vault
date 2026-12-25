//! The body of a read from another device: exactly as many bytes as the serving device announced.

use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};

use crate::files::peer::client::PeerLink;
use crate::files::peer::store::storage_error_of;
use crate::files::peer::wire::{Caller, FailCode, Op, Reply, READ_VERSION};
use crate::remote_storage::{StorageError, VersionedRead};

impl PeerLink {
    /// Sends the [`Op::ReadVersion`] `op`; [`StorageError::Unsupported`] for a serving device that
    /// does not know it, [`StorageError::Protocol`] for one that answers but cannot read its source.
    pub async fn read_version(
        &self,
        caller: Caller,
        op: Op,
    ) -> Result<VersionedRead, StorageError> {
        if self.features & READ_VERSION == 0 {
            return Err(StorageError::Unsupported);
        }
        let (reply, recv) = self.ask(caller, op).await?;
        match reply {
            Reply::ReadingVersion { size, len, etag } => Ok(VersionedRead {
                size,
                len,
                etag,
                reader: Box::new(ExactBytes::new(recv.take(len), len)),
            }),
            Reply::Failed(FailCode::SourceUnavailable) => Err(StorageError::Protocol),
            Reply::Failed(code) => Err(storage_error_of(code)),
            _ => Err(StorageError::Protocol),
        }
    }
}

/// A peer must deliver exactly the byte count it announced. Without this guard, a file that
/// shrinks after the server's metadata check is silently returned as a successful truncated read.
pub struct ExactBytes<R> {
    inner: R,
    remaining: u64,
}

impl<R> ExactBytes<R> {
    pub fn new(inner: R, expected: u64) -> Self {
        Self {
            inner,
            remaining: expected,
        }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for ExactBytes<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        if self.remaining == 0 {
            return Poll::Ready(Ok(()));
        }
        let before = buf.filled().len();
        match Pin::new(&mut self.inner).poll_read(cx, buf) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(())) => {
                let read = buf.filled().len() - before;
                if read == 0 {
                    return Poll::Ready(Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "peer returned fewer bytes than announced",
                    )));
                }
                self.remaining = self.remaining.saturating_sub(read as u64);
                Poll::Ready(Ok(()))
            }
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
        }
    }
}
