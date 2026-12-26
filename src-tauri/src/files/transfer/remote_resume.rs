//! A read from another device that survives a break (spec 125 FR-012 to FR-015, research R6, R7): it
//! waits until the device is back and reads on from the byte it stopped at, bound to the version of
//! the file it began with. A source without such a binding starts again from zero.

use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::time::{timeout, Instant};

use super::{Run, Stop};
use crate::files::storage_source::{storage_error, StorageFiles};
use crate::files::transfer::local::{Hooks, WaitNews};
use crate::remote_storage::{Protocol, StorageError};

/// The waits before each new try; the last one repeats, so a copy goes on within 30 seconds (SC-004).
pub const WAITS: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(15),
];

/// How long one try to open the file may take.
const OPEN: Duration = Duration::from_secs(15);

/// How often in a row the device may answer without giving a byte: then its disk or the storage behind
/// it fails, not the connection, and waiting does not help.
const IN_VAIN: usize = 20;

/// Whether a read from `files` waits: only from another device, and only where the transfer may.
pub(super) fn waits(hooks: &Hooks<'_>, files: &StorageFiles) -> bool {
    hooks.waiting.is_some() && files.access().location.protocol == Protocol::Peer
}

/// What [`ResumingRead::read`] gives.
pub(super) enum Got {
    /// So many bytes; 0 at the end of the file.
    Bytes(usize),
    /// The next bytes are the first of the file again.
    Restart,
}

/// The bytes of one file of another device.
pub(super) struct ResumingRead<'f> {
    files: &'f StorageFiles,
    key: &'f str,
    /// How many bytes were handed out.
    offset: u64,
    /// The version they are of; `None` while the source cannot bind a read to one.
    etag: Option<String>,
    reader: Option<Box<dyn AsyncRead + Send + Unpin>>,
    in_vain: usize,
}

impl<'f> ResumingRead<'f> {
    /// Reads `key` from the byte `offset` of its version `etag` on; from the start, any version.
    pub(super) fn new(
        files: &'f StorageFiles,
        key: &'f str,
        offset: u64,
        etag: Option<String>,
    ) -> Self {
        Self {
            files,
            key,
            offset,
            etag,
            reader: None,
            in_vain: 0,
        }
    }

    /// The version the bytes are of, once known.
    pub(super) fn etag(&self) -> Option<&str> {
        self.etag.as_deref()
    }

    /// The next bytes, after waiting for the device as long as it takes.
    pub(super) fn read(&mut self, run: &mut Run<'_, '_>, buf: &mut [u8]) -> Result<Got, Stop> {
        let mut told = false;
        let got = self.read_or_wait(run, buf, &mut told);
        if told {
            tell(run, WaitNews::Running);
        }
        got
    }

    fn read_or_wait(
        &mut self,
        run: &mut Run<'_, '_>,
        buf: &mut [u8],
        told: &mut bool,
    ) -> Result<Got, Stop> {
        let mut refused = false;
        for tries in 0.. {
            let error = match self.attempt(run, buf)? {
                Ok(read) => return Ok(Got::Bytes(read)),
                Err(error) => error,
            };
            let mut restart = self.offset > 0 && self.etag.is_none();
            match error {
                StorageError::Network | StorageError::TimedOut if self.in_vain < IN_VAIN => {
                    refused = false;
                }
                // The device is there, but not its source: a break of its own, or lost credentials.
                StorageError::Protocol if self.in_vain < IN_VAIN => {
                    self.in_vain += 1;
                    refused = false;
                }
                // A connection that breaks during the handshake looks like a refusal.
                StorageError::MissingRight if !refused => refused = true,
                // The device came back without the bound read, or with another source behind it.
                StorageError::Unsupported if self.offset > 0 => restart = true,
                error => return Err(Stop::Failed(storage_error(error))),
            }
            if !*told {
                *told = true;
                tell(run, WaitNews::Waiting);
            }
            pause(run, tries)?;
            if restart {
                self.offset = 0;
                self.etag = None;
                tell(run, WaitNews::Restarted);
                return Ok(Got::Restart);
            }
        }
        unreachable!("the tries do not end")
    }

    /// One try, which a cancel ends at once.
    fn attempt(
        &mut self,
        run: &Run<'_, '_>,
        buf: &mut [u8],
    ) -> Result<Result<usize, StorageError>, Stop> {
        run.handle.block_on(async {
            tokio::select! {
                biased;
                () = run.hooks.cancel.cancelled() => Err(Stop::Cancelled),
                got = self.next(buf) => Ok(got),
            }
        })
    }

    async fn next(&mut self, buf: &mut [u8]) -> Result<usize, StorageError> {
        let mut reader = match self.reader.take() {
            Some(reader) => reader,
            None => self.open().await?,
        };
        match reader.read(buf).await {
            Ok(read) => {
                self.offset += read as u64;
                self.in_vain = 0;
                self.reader = Some(reader);
                Ok(read)
            }
            Err(_) => {
                self.in_vain += 1;
                Err(StorageError::Network)
            }
        }
    }

    /// Opens the file at the byte to read next.
    async fn open(&mut self) -> Result<Box<dyn AsyncRead + Send + Unpin>, StorageError> {
        let (store, access) = (self.files.store(), self.files.access());
        let deadline = Instant::now() + OPEN;
        let expected = self.etag.as_deref();
        match store
            .read_version(access, self.key, self.offset, u64::MAX, expected, deadline)
            .await
        {
            Ok(read) => {
                if self.etag.is_none() {
                    self.etag = read.etag;
                }
                Ok(read.reader)
            }
            // An older HaexVault; nothing was handed out yet, or `read` would have started over. It
            // gives the file up to its end of now, which a break may have moved.
            Err(StorageError::Unsupported) if self.etag.is_none() => {
                store
                    .get_range(access, self.key, 0, u64::MAX, deadline)
                    .await
            }
            Err(error) => Err(error),
        }
    }
}

pub(super) fn tell(run: &mut Run<'_, '_>, news: WaitNews) {
    if let Some(waiting) = &mut run.hooks.waiting {
        (waiting.tell)(news);
    }
}

/// Waits before the try after number `tries`; a cancel ends it.
fn pause(run: &Run<'_, '_>, tries: usize) -> Result<(), Stop> {
    let waits = run.hooks.waiting.as_ref().map_or(&[][..], |w| w.waits);
    let wait = waits.get(tries).or(waits.last()).copied();
    let cancelled = run.hooks.cancel.cancelled();
    match run
        .handle
        .block_on(timeout(wait.unwrap_or_default(), cancelled))
    {
        Ok(()) => Err(Stop::Cancelled),
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
#[path = "remote_resume_tests.rs"]
pub(super) mod tests;

#[cfg(test)]
#[path = "remote_resume_peer_tests.rs"]
mod peer_tests;
