//! A file held open for the media server (spec 109 research R2, FR-015): an extension's stream
//! reads the file it was authorized for, not whatever its name points to later. The source takes
//! an open [`std::fs::File`], reads its size once and reads every range by position, so a swapped
//! link, a deleted name or a file that grew changes nothing about what is served, and two
//! ranges read side by side do not share a file offset.

use std::io::{Cursor, ErrorKind};
use std::sync::Arc;

use async_trait::async_trait;
use tokio::io::AsyncRead;
use tokio_util::io::StreamReader;

use super::media::server::CHUNK;
use super::streaming::StreamingSource;

/// An open regular file as a streaming source.
pub struct OpenFileSource {
    file: Arc<std::fs::File>,
    size: u64,
    content_type: String,
}

impl OpenFileSource {
    /// Takes `file`, an open file, and reads its size now. Anything but a regular file (a folder, a
    /// device, a pipe, a provider's stream) is refused: it has no size to promise and cannot be read
    /// by position.
    pub fn new(file: std::fs::File, content_type: impl Into<String>) -> std::io::Result<Self> {
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(std::io::Error::new(
                ErrorKind::InvalidInput,
                "not a regular file",
            ));
        }
        Ok(Self {
            file: Arc::new(file),
            size: metadata.len(),
            content_type: content_type.into(),
        })
    }
}

impl OpenFileSource {
    /// The size read when the file was opened, which never changes.
    pub fn size_at_opening(&self) -> u64 {
        self.size
    }
}

/// Reads at `position` without moving a shared offset.
fn read_at(file: &std::fs::File, buffer: &mut [u8], position: u64) -> std::io::Result<usize> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_at(file, buffer, position)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::FileExt::seek_read(file, buffer, position)
    }
}

/// The state of a range being read: the file, where the next piece starts and where the range ends.
struct ReadRange {
    file: Arc<std::fs::File>,
    position: u64,
    end: u64,
}

#[async_trait]
impl StreamingSource for OpenFileSource {
    async fn size(&self) -> std::io::Result<u64> {
        Ok(self.size)
    }

    async fn open_range(
        &self,
        start: u64,
        len: u64,
    ) -> std::io::Result<Box<dyn AsyncRead + Send + Unpin>> {
        let end = self.size.min(start.saturating_add(len));
        let state = ReadRange {
            file: Arc::clone(&self.file),
            position: start.min(end),
            end,
        };
        // One piece per step, read on a blocking thread, so a range of any size holds one piece.
        let pieces = futures::stream::unfold(state, |state| async move {
            if state.position >= state.end {
                return None;
            }
            let want =
                usize::try_from((state.end - state.position).min(CHUNK as u64)).unwrap_or(CHUNK);
            let (file, position) = (Arc::clone(&state.file), state.position);
            let read = tokio::task::spawn_blocking(move || {
                // ponytail: every piece is a fresh buffer filled by one positional read and then
                // handed on; a pool of buffers would save one allocation per 256 KiB.
                let mut buffer = vec![0u8; want];
                let read = read_at(&file, &mut buffer, position)?;
                buffer.truncate(read);
                Ok::<_, std::io::Error>(buffer)
            })
            .await
            .unwrap_or_else(|error| Err(std::io::Error::other(error)));
            match read {
                Ok(piece) if !piece.is_empty() => {
                    let next = ReadRange {
                        position: state.position + piece.len() as u64,
                        ..state
                    };
                    Some((Ok(Cursor::new(piece)), next))
                }
                // The file ended before the size read at opening: it shrank. The body ends with
                // an error, so the client sees a failed request, not a short answer that looks whole.
                Ok(_) => Some((
                    Err(std::io::Error::from(ErrorKind::UnexpectedEof)),
                    ReadRange {
                        position: state.end,
                        ..state
                    },
                )),
                Err(error) => Some((
                    Err(error),
                    ReadRange {
                        position: state.end,
                        ..state
                    },
                )),
            }
        });
        Ok(Box::new(StreamReader::new(Box::pin(pieces))))
    }

    fn content_type(&self) -> &str {
        &self.content_type
    }
}

#[cfg(test)]
#[path = "streaming_open_tests.rs"]
mod tests;
