//! The suite `files`: the operating system's own file calls (spec 111 R6, spec 109 FR-015).
//!
//! Open a file and read it at offsets, keep reading the file that was opened after the name was
//! pointed somewhere else (a link swap), and the refusal on a system without free paths. The check
//! with a big file is skipped, with the reason and the free space, when the disk is too full to
//! make one (edge case of the spec).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::AsyncReadExt;

use super::{Env, FreeBytes};
use crate::files::streaming::StreamingSource;
use crate::files::streaming_open::OpenFileSource;
use crate::selftest::suite::{Check, CheckFuture, Outcome, Progress, Suite};

const MIB: u64 = 1024 * 1024;
/// The file of the offset check.
const SMALL_FILE_BYTES: usize = 3 * 1024 * 1024;

/// The byte at `index` of the files this suite makes: not a repeating block of any usual size, so a
/// range read from the wrong place differs.
pub fn byte_at(index: u64) -> u8 {
    let mixed = index.wrapping_mul(2_654_435_761) >> 13;
    u8::try_from((mixed ^ (index >> 21)) & 0xff).unwrap_or(0)
}

/// Writes `size` bytes of [`byte_at`] to `path` in parts of one MiB.
pub fn write_pattern(path: &Path, size: u64) -> std::io::Result<()> {
    write_pattern_cancellable(path, size, &AtomicBool::new(false))
}

pub(super) fn write_pattern_cancellable(
    path: &Path,
    size: u64,
    cancelled: &AtomicBool,
) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    let mut at = 0u64;
    while at < size {
        if cancelled.load(Ordering::Relaxed) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "self-test was cancelled",
            ));
        }
        let part = (size - at).min(MIB);
        let buffer: Vec<u8> = (at..at + part).map(byte_at).collect();
        file.write_all(&buffer)?;
        at += part;
    }
    file.sync_all()
}

pub(super) struct CancelOnDrop(Arc<AtomicBool>);

impl CancelOnDrop {
    pub(super) fn new() -> (Self, Arc<AtomicBool>) {
        let cancelled = Arc::new(AtomicBool::new(false));
        (Self(cancelled.clone()), cancelled)
    }
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// A folder of this run that is created now and removed with the guard.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(base: &Path, name: &str) -> std::io::Result<Self> {
        let path = base.join(name);
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `Some(reason)` when the disk under `scratch` cannot hold `need` bytes with a margin of the same
/// size; the reason names the free space. A disk whose free space is unknown is not refused.
pub fn too_little_space(free_bytes: &FreeBytes, scratch: &Path, need: u64) -> Option<String> {
    let free = free_bytes(scratch)?;
    let wanted = need.saturating_mul(2);
    (free < wanted).then(|| {
        format!(
            "needs {} MiB free, the device has {} MiB",
            wanted / MIB,
            free / MIB
        )
    })
}

fn failed(tried: &str, seen: impl Into<String>) -> Outcome {
    Outcome::Failed {
        tried: tried.to_owned(),
        seen: seen.into(),
    }
}

async fn read_range(source: &OpenFileSource, start: u64, len: u64) -> Result<Vec<u8>, String> {
    let mut reader = source
        .open_range(start, len)
        .await
        .map_err(|error| format!("could not open the range {start}+{len}: {error}"))?;
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .await
        .map_err(|error| format!("could not read the range {start}+{len}: {error}"))?;
    Ok(bytes)
}

async fn offsets(scratch: PathBuf, progress: Progress) -> Outcome {
    const TRIED: &str = "opened a file and read it at offsets";
    let scratch = match Scratch::new(&scratch, "offsets") {
        Ok(scratch) => scratch,
        Err(error) => return failed(TRIED, format!("could not make the folder: {error}")),
    };
    let path = scratch.path().join("file.bin");
    progress.step("writing the file");
    if let Err(error) = write_pattern(&path, SMALL_FILE_BYTES as u64) {
        return failed(TRIED, format!("could not write the file: {error}"));
    }
    progress.step("opening the file");
    let source = match std::fs::File::open(&path)
        .and_then(|file| OpenFileSource::new(file, "application/octet-stream"))
    {
        Ok(source) => source,
        Err(error) => return failed(TRIED, format!("could not open the file: {error}")),
    };
    if source.size_at_opening() != SMALL_FILE_BYTES as u64 {
        return failed(
            TRIED,
            format!(
                "the size is {}, expected {SMALL_FILE_BYTES}",
                source.size_at_opening()
            ),
        );
    }
    let size = SMALL_FILE_BYTES as u64;
    // The start, a piece across the end of a megabyte, the last bytes, and a range past the end.
    for (start, len) in [
        (0, 4096),
        (MIB - 100, 300),
        (size - 16, 16),
        (size - 8, 100),
    ] {
        progress.step(format!("reading {len} bytes at offset {start}"));
        let seen = match read_range(&source, start, len).await {
            Ok(seen) => seen,
            Err(error) => return failed(TRIED, error),
        };
        let end = (start + len).min(size);
        let expected: Vec<u8> = (start..end).map(byte_at).collect();
        if seen != expected {
            return failed(
                TRIED,
                format!(
                    "the {} bytes at offset {start} are not the bytes that were written",
                    seen.len()
                ),
            );
        }
    }
    Outcome::Passed
}

#[cfg(unix)]
fn link(target: &Path, name: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, name)
}

#[cfg(windows)]
fn link(target: &Path, name: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(target, name)
}

async fn link_swap(scratch: PathBuf, progress: Progress) -> Outcome {
    const TRIED: &str = "opened a file through a link, pointed the link elsewhere and read on";
    let scratch = match Scratch::new(&scratch, "link-swap") {
        Ok(scratch) => scratch,
        Err(error) => return failed(TRIED, format!("could not make the folder: {error}")),
    };
    let (first, second, name) = (
        scratch.path().join("first.bin"),
        scratch.path().join("second.bin"),
        scratch.path().join("link"),
    );
    progress.step("writing the two files");
    let content_of = |seed: u64| -> Vec<u8> { (0..4096u64).map(|i| byte_at(i + seed)).collect() };
    if let Err(error) = std::fs::write(&first, content_of(0))
        .and_then(|()| std::fs::write(&second, content_of(7_777)))
    {
        return failed(TRIED, format!("could not write the files: {error}"));
    }
    progress.step("making the link");
    match link(&first, &name) {
        Ok(()) => {}
        // Windows without the right to make links, or a file system that has none.
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::Unsupported
            ) =>
        {
            return Outcome::NotApplicable {
                reason: format!("this system does not let the app make links here: {error}"),
            }
        }
        Err(error) => return failed(TRIED, format!("could not make the link: {error}")),
    }
    progress.step("opening the file through the link");
    let source = match std::fs::File::open(&name)
        .and_then(|file| OpenFileSource::new(file, "application/octet-stream"))
    {
        Ok(source) => source,
        Err(error) => return failed(TRIED, format!("could not open the link: {error}")),
    };
    progress.step("pointing the link at the other file");
    if let Err(error) = std::fs::remove_file(&name).and_then(|()| link(&second, &name)) {
        return failed(TRIED, format!("could not move the link: {error}"));
    }
    let seen = match read_range(&source, 0, 4096).await {
        Ok(seen) => seen,
        Err(error) => return failed(TRIED, error),
    };
    if seen != content_of(0) {
        return failed(
            TRIED,
            "the open file now gives the content of the file the link points to",
        );
    }
    Outcome::Passed
}

async fn big_file(
    scratch: PathBuf,
    size: u64,
    free_bytes: FreeBytes,
    progress: Progress,
) -> Outcome {
    const TRIED: &str = "wrote a big file and read ranges spread over it";
    if let Some(reason) = too_little_space(&free_bytes, &scratch, size) {
        return Outcome::Skipped { reason };
    }
    let scratch = match Scratch::new(&scratch, "big-file") {
        Ok(scratch) => scratch,
        Err(error) => return failed(TRIED, format!("could not make the folder: {error}")),
    };
    let path = scratch.path().join("big.bin");
    progress.step(format!("writing {} MiB", size / MIB));
    let (cancel_guard, cancelled) = CancelOnDrop::new();
    let target = path.clone();
    let _scratch = match tokio::task::spawn_blocking(move || {
        write_pattern_cancellable(&target, size, &cancelled).map(|()| scratch)
    })
    .await
    {
        Ok(Ok(scratch)) => scratch,
        Ok(Err(error)) => return failed(TRIED, format!("could not write the file: {error}")),
        Err(error) => return failed(TRIED, format!("the check stopped: {error}")),
    };
    drop(cancel_guard);
    let source = match std::fs::File::open(&path)
        .and_then(|file| OpenFileSource::new(file, "application/octet-stream"))
    {
        Ok(source) => source,
        Err(error) => return failed(TRIED, format!("could not open the file: {error}")),
    };
    if source.size_at_opening() != size {
        return failed(
            TRIED,
            format!("the size is {}, expected {size}", source.size_at_opening()),
        );
    }
    for tenth in 0..10u64 {
        let start = (size / 10 * tenth + 1_000_003).min(size - 4096);
        progress.step(format!("reading 4096 bytes at offset {start}"));
        let seen = match read_range(&source, start, 4096).await {
            Ok(seen) => seen,
            Err(error) => return failed(TRIED, error),
        };
        let expected: Vec<u8> = (start..start + 4096).map(byte_at).collect();
        if seen != expected {
            return failed(
                TRIED,
                format!("the bytes at offset {start} are not the bytes that were written"),
            );
        }
    }
    Outcome::Passed
}

async fn free_paths(access: Option<super::platform::AllFilesAccess>) -> Outcome {
    const TRIED: &str = "listed the shared storage without the permission for all files";
    let Some(access) = access else {
        return Outcome::NotApplicable {
            reason: "only Android restricts paths outside the app's folders".to_owned(),
        };
    };
    let granted = match tokio::task::spawn_blocking(move || access()).await {
        Ok(Ok(granted)) => granted,
        Ok(Err(error)) => return failed(TRIED, format!("the permission is unknown: {error}")),
        Err(error) => return failed(TRIED, format!("the check stopped: {error}")),
    };
    if granted {
        return Outcome::NotApplicable {
            reason: "the permission for all files is granted on this device".to_owned(),
        };
    }
    match tokio::task::spawn_blocking(|| {
        std::fs::read_dir("/storage/emulated/0").map(Iterator::count)
    })
    .await
    {
        Ok(Err(error)) if error.kind() == std::io::ErrorKind::PermissionDenied => Outcome::Passed,
        Ok(Err(error)) => failed(
            TRIED,
            format!("could not check shared storage access: {error}"),
        ),
        Ok(Ok(count)) => Outcome::NotApplicable {
            reason: format!(
                "shared storage permits listing {count} entries; listing alone does not establish file access"
            ),
        },
        Err(error) => failed(TRIED, format!("the check stopped: {error}")),
    }
}

fn check(
    id: &'static str,
    name: &'static str,
    run: impl Fn(Progress) -> CheckFuture + Send + Sync + 'static,
) -> Check {
    Check {
        id,
        name,
        depends_on: &[],
        deadline: Duration::from_secs(120),
        run: Box::new(run),
    }
}

/// The suite; the files of its checks are made under `env.scratch`.
pub fn suite(env: &Env) -> Suite {
    let (scratch_a, scratch_b, scratch_c) = (
        env.scratch.clone(),
        env.scratch.clone(),
        env.scratch.clone(),
    );
    let (big, free_bytes) = (env.big_file_bytes, env.free_bytes.clone());
    let access = env.all_files_access.clone();
    Suite {
        id: "files",
        checks: vec![
            check(
                "files.offsets",
                "Open a file and read at offsets",
                move |progress| Box::pin(offsets(scratch_a.clone(), progress)),
            ),
            check(
                "files.link_swap",
                "A swapped link does not change an open file",
                move |progress| Box::pin(link_swap(scratch_b.clone(), progress)),
            ),
            check(
                "files.big_file",
                "A big file written and read at offsets",
                move |progress| {
                    Box::pin(big_file(
                        scratch_c.clone(),
                        big,
                        free_bytes.clone(),
                        progress,
                    ))
                },
            ),
            check(
                "files.free_paths",
                "Paths outside the app's folders are refused",
                move |_| Box::pin(free_paths(access.clone())),
            ),
        ],
    }
}
