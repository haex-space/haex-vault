//! Down from a storage or another device into a folder of this device (FR-020): into a part file
//! beside the target, which gets the name at the end. The copy may have waited for hours by then, so a
//! name that was free when it began and is taken now asks as any other.

use std::io::{ErrorKind, Seek, Write};
use std::path::Path;

use tokio::io::{AsyncRead, AsyncReadExt};

use super::resume::{self, Got, ResumingRead};
use super::{soon, Place, Run, Stop};
use crate::files::local::ops::io_error;
use crate::files::storage_source::{storage_error, StorageFiles};
use crate::files::transfer::entries::{entry_name, free_name, place_new};
use crate::files::transfer::local::CHUNK;
use crate::files::transfer::ConflictChoice;
use crate::files::FilesError;
use crate::remote_storage::StorageError;

/// Where the bytes of a file come from.
enum Source<'f> {
    Plain(Box<dyn AsyncRead + Send + Unpin>),
    Resuming(ResumingRead<'f>),
}

impl Run<'_, '_> {
    /// Fills a part file beside `path` with `fetch` and gives it the name at the end; only with
    /// `replace` over an entry that is there. The file keeps the source's time of change
    /// `modified_ms` when that is known (spec 061 FR-016).
    pub(super) fn download(
        &mut self,
        path: &Path,
        replace: bool,
        modified_ms: Option<i64>,
        fetch: impl FnOnce(&mut Self, &Path) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        let folder = path
            .parent()
            .ok_or_else(|| FilesError::invalid_path("no target folder"))?;
        std::fs::create_dir_all(folder).map_err(|error| io_error(error, folder))?;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let part = folder.join(format!(".{name}.haex-part-{}", uuid::Uuid::new_v4()));
        let result = fetch(self, &part).and_then(|()| {
            if let Some(ms) = modified_ms.filter(|ms| *ms > 0) {
                keep_time(&part, ms);
            }
            self.publish(&part, path, replace)
        });
        if result.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        result
    }

    fn publish(&mut self, part: &Path, path: &Path, mut replace: bool) -> Result<(), Stop> {
        let mut target = path.to_path_buf();
        loop {
            let placed = if replace {
                (self.hooks.rename)(part, &target)
            } else {
                place_new(part, &target, self.hooks.rename)
            };
            match placed {
                Err(error) if !replace && error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(io_error(error, &target).into()),
                Ok(()) => {
                    self.written.add(&target.to_string_lossy());
                    return Ok(());
                }
            }
            let name = entry_name(&target)?.to_string_lossy().into_owned();
            let place = Place::Device {
                path: target.clone(),
                replace,
            };
            match self.choose_for(&name, &place)? {
                ConflictChoice::Skip => return Err(Stop::Skipped),
                ConflictChoice::Replace => replace = true,
                ConflictChoice::KeepBoth => {
                    target = free_name(target.parent().unwrap_or(path), &name);
                }
            }
        }
    }

    /// Reads the `size` bytes of `key` into the part file `part`.
    pub(super) fn fetch(
        &mut self,
        files: &StorageFiles,
        key: &str,
        size: u64,
        part: &Path,
    ) -> Result<(), Stop> {
        let mut source = if resume::waits(self.hooks, files) {
            Source::Resuming(ResumingRead::new(files, key))
        } else {
            Source::Plain(self.retried(|| {
                self.handle.block_on(
                    files
                        .store()
                        .get_range(files.access(), key, 0, size, soon()),
                )
            })?)
        };
        let before = self.done.bytes;
        let mut out = std::fs::File::create(part).map_err(|error| io_error(error, part))?;
        let mut buf = vec![0u8; CHUNK];
        loop {
            self.check()?;
            let read = match &mut source {
                Source::Plain(reader) => self
                    .handle
                    .block_on(reader.read(&mut buf))
                    .map_err(|_| Stop::Failed(storage_error(StorageError::Network)))?,
                Source::Resuming(reader) => match reader.read(self, &mut buf)? {
                    Got::Bytes(read) => read,
                    Got::Restart => {
                        out.set_len(0)
                            .and_then(|()| out.rewind())
                            .map_err(|error| io_error(error, part))?;
                        self.done.bytes = before;
                        self.report();
                        continue;
                    }
                },
            };
            if read == 0 {
                break;
            }
            out.write_all(&buf[..read])
                .map_err(|error| io_error(error, part))?;
            self.done.bytes += read as u64;
            self.report();
        }
        out.sync_all().map_err(|error| io_error(error, part).into())
    }
}

/// Gives `part` the time of change `ms`; a file system that refuses keeps its own, as a copy on
/// the device does.
fn keep_time(part: &Path, ms: i64) {
    let time = filetime::FileTime::from_unix_time(
        ms.div_euclid(1000),
        u32::try_from(ms.rem_euclid(1000)).unwrap_or(0) * 1_000_000,
    );
    let _ = filetime::set_file_mtime(part, time);
}
