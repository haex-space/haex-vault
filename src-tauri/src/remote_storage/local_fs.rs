//! The building blocks of [`super::local::LocalStore`] (spec 048 research R15): a key as a path
//! under the root that neither `..` nor a link leaves, the entries of a folder as WebDAV and SFTP
//! list them, the marks of a file, and errors without a path (FR-027).

use std::fs::{self, Metadata};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf, Take};
use zeroize::Zeroizing;

use super::tree::{is_part, part_name, DirEntry};
use super::{
    Access, Addressing, Credentials, EndpointScope, Location, PasswordCredentials, Protocol,
    ProviderKind, StorageError,
};
use crate::files::local::edit::is_path_part;
use crate::files::transfer::entries::place_new;
use crate::passwords::clock;

/// What a call needs to reach the folder `root` (absolute) on this device; it needs no
/// credentials, so they are empty.
pub fn access_of(root: &Path) -> Access {
    Access {
        location: Location {
            protocol: Protocol::Local,
            provider_kind: ProviderKind::Other,
            endpoint: String::new(),
            endpoint_scope: EndpointScope::Local,
            region: String::new(),
            addressing: Addressing::Path,
            bucket: root.to_string_lossy().into_owned(),
            host_key: None,
        },
        credentials: Credentials::Password(PasswordCredentials {
            username: String::new(),
            password: Zeroizing::new(String::new()),
        }),
    }
}

/// The path of `key` under `root` (an absolute folder). A key with an empty, `.` or `..` part, a
/// leading `/`, a `\`, a NUL or (Windows) a `:` is refused, and so is a path whose existing part
/// leads out of `root` through a link. A key ending in `/` names the folder.
pub(crate) fn resolve(root: &Path, key: &str) -> Result<PathBuf, StorageError> {
    if !root.is_absolute() {
        return Err(StorageError::AccessDenied);
    }
    let trimmed = key.strip_suffix('/').unwrap_or(key);
    let parts: Vec<&str> = if trimmed.is_empty() {
        Vec::new()
    } else {
        trimmed.split('/').collect()
    };
    let bad = |part: &&str| {
        !is_path_part(part) || part.contains('\\') || (cfg!(windows) && part.contains(':'))
    };
    if key.starts_with('/') || parts.iter().any(bad) {
        return Err(StorageError::AccessDenied);
    }
    let base = fs::canonicalize(root).map_err(error_of)?;
    let mut path = base.clone();
    let mut existing = true;
    for part in parts {
        path.push(part);
        if !existing {
            continue;
        }
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                path = fs::canonicalize(&path).map_err(|_| StorageError::AccessDenied)?;
                if !path.starts_with(&base) {
                    return Err(StorageError::AccessDenied);
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => existing = false,
            Err(error) => return Err(error_of(error)),
        }
    }
    // Only plain names were added, so this holds unless a link said otherwise above.
    debug_assert!(path.components().all(|c| c != Component::ParentDir));
    Ok(path)
}

/// The path of `key` for a call that changes something: never the root itself.
pub(super) fn resolve_below(root: &Path, key: &str) -> Result<PathBuf, StorageError> {
    let path = resolve(root, key)?;
    match fs::canonicalize(root) {
        Ok(base) if base == path => Err(StorageError::AccessDenied),
        _ => Ok(path),
    }
}

/// A local error as a [`StorageError`]; only its kind is logged, never the path.
pub(crate) fn error_of(error: io::Error) -> StorageError {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => StorageError::NotFound,
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            StorageError::AccessDenied
        }
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => StorageError::QuotaExceeded,
        kind => {
            log::warn!("local storage: {kind}");
            StorageError::Network
        }
    }
}

fn millis(time: io::Result<SystemTime>) -> i64 {
    time.map(clock::unix_millis).unwrap_or(0)
}

/// The time of `meta` as S3 lists it (`2026-10-13T09:41:45.123Z`).
pub(super) fn iso_of(meta: &Metadata) -> String {
    clock::format_millis(millis(meta.modified()))
}

/// The time of `meta` as an HTTP date, as a `HEAD` answers.
pub(super) fn http_date_of(meta: &Metadata) -> Option<String> {
    meta.modified().ok().map(httpdate::fmt_http_date)
}

/// A mark that changes with the content: size, time to the nanosecond and (Unix) the inode, which
/// every write through a temporary file renews. Windows has no stable file index, so there it is
/// size and time.
pub(crate) fn etag_of(meta: &Metadata) -> String {
    let nanos = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    #[cfg(unix)]
    let inode = std::os::unix::fs::MetadataExt::ino(meta);
    #[cfg(not(unix))]
    let inode = 0u64;
    format!("\"{:x}-{nanos:x}-{inode:x}\"", meta.len())
}

/// How long a file must be unchanged before its [`etag_of`] counts: a file system may round times to
/// two seconds (FAT), so a write right after another can keep the same time.
const SETTLED: Duration = Duration::from_secs(3);

/// [`etag_of`], if every later write surely changes it (spec 125 research R7). It holds one value for
/// all times before 1970, so such a file has none.
fn version_of(meta: &Metadata) -> Option<String> {
    let modified = meta.modified().ok()?;
    modified.duration_since(UNIX_EPOCH).ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    (age >= SETTLED).then(|| etag_of(meta))
}

/// Opens the file `path` at `start`, with its size and mark; with `expected` only while it still
/// carries that mark. Both come from the opened file, so no other file can slip in between.
pub(super) fn open_version(
    path: &Path,
    start: u64,
    expected: Option<&str>,
) -> Result<(fs::File, u64, Option<String>), StorageError> {
    let mut file = fs::File::open(path).map_err(error_of)?;
    let meta = file.metadata().map_err(error_of)?;
    if !meta.is_file() {
        return Err(StorageError::NotFound);
    }
    if expected.is_some_and(|expected| expected != etag_of(&meta)) {
        return Err(StorageError::Conflict);
    }
    file.seek(SeekFrom::Start(start)).map_err(error_of)?;
    Ok((file, meta.len(), version_of(&meta)))
}

/// The next `len` bytes of `file`; with `expected` the read fails when the file was changed in place
/// before all of them were read.
pub(super) fn reader_of(
    file: fs::File,
    len: u64,
    expected: Option<String>,
) -> io::Result<Box<dyn AsyncRead + Send + Unpin>> {
    let Some(expected) = expected else {
        return Ok(Box::new(tokio::fs::File::from_std(file).take(len)));
    };
    Ok(Box::new(BoundReader {
        checked: file.try_clone()?,
        inner: tokio::fs::File::from_std(file).take(len),
        expected,
    }))
}

/// Gives the last bytes only while the file still carries its mark: whoever got all of them got one
/// version.
struct BoundReader {
    inner: Take<tokio::fs::File>,
    /// The same open file, to look at its mark.
    checked: fs::File,
    expected: String,
}

impl AsyncRead for BoundReader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        std::task::ready!(Pin::new(&mut self.inner).poll_read(cx, buf))?;
        if self.inner.limit() == 0 && etag_of(&self.checked.metadata()?) != self.expected {
            buf.set_filled(before);
            return Poll::Ready(Err(io::Error::other("the file changed while it was read")));
        }
        Poll::Ready(Ok(()))
    }
}

/// The entries of the folder `dir`, without haex-vault's temporary files and without links (a link
/// could lead out of the root; haex-vault never writes one into an encrypted folder).
pub(super) fn read_entries(dir: &Path) -> Result<Vec<DirEntry>, StorageError> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(error_of)? {
        let entry = entry.map_err(error_of)?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let meta = match entry.path().symlink_metadata() {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error_of(error)),
        };
        if meta.file_type().is_symlink() || is_part(&name) {
            continue;
        }
        entries.push(DirEntry {
            name,
            is_dir: meta.is_dir(),
            size: if meta.is_dir() { 0 } else { meta.len() },
            modified: iso_of(&meta),
            etag: etag_of(&meta),
        });
    }
    Ok(entries)
}

/// A new temporary file next to `path`.
pub(super) fn part_of(path: &Path) -> PathBuf {
    path.with_file_name(part_name())
}

/// Creates the folder of `path` with every missing parent.
pub(super) fn make_parent(path: &Path) -> Result<(), StorageError> {
    match path.parent() {
        Some(parent) => fs::create_dir_all(parent).map_err(error_of),
        None => Ok(()),
    }
}

/// Writes the temporary file `part` through to the disk. The handle may write: Windows refuses
/// the flush on a read-only one ("access denied"), which made every write to a folder here fail.
fn sync(part: &Path) -> io::Result<()> {
    fs::OpenOptions::new().write(true).open(part)?.sync_all()
}

/// Moves the finished temporary file `part` onto `path`; on failure the temporary file goes.
pub(super) fn settle(part: &Path, path: &Path) -> Result<(), StorageError> {
    let moved = sync(part).and_then(|()| fs::rename(part, path));
    if let Err(error) = moved {
        let _ = fs::remove_file(part);
        return Err(error_of(error));
    }
    Ok(())
}

/// Moves a finished upload onto a new name without replacing an entry that appeared meanwhile.
pub(super) fn settle_if_absent(part: &Path, path: &Path) -> Result<(), StorageError> {
    let placed = sync(part).and_then(|()| place_new(part, path, &|from, to| fs::rename(from, to)));
    if let Err(error) = placed {
        let _ = fs::remove_file(part);
        return if error.kind() == io::ErrorKind::AlreadyExists {
            Err(StorageError::Conflict)
        } else {
            Err(error_of(error))
        };
    }
    Ok(())
}

/// Writes `body` to `path` through a temporary file (FR-047).
pub(super) fn write_whole(path: &Path, body: &[u8]) -> Result<(), StorageError> {
    make_parent(path)?;
    let part = part_of(path);
    if let Err(error) = fs::write(&part, body) {
        let _ = fs::remove_file(&part);
        return Err(error_of(error));
    }
    settle(&part, path)
}

/// Appends `body` to the temporary file of an upload, all of it or nothing, so the part can be
/// sent again.
pub(super) fn append(part: &Path, body: &[u8]) -> Result<(), StorageError> {
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(part)
        .map_err(error_of)?;
    let before = file.metadata().map_err(error_of)?.len();
    file.write_all(body).map_err(|error| {
        // Windows truncates only through a handle that may write anywhere.
        let cut = fs::OpenOptions::new()
            .write(true)
            .open(part)
            .and_then(|file| file.set_len(before));
        if cut.is_err() {
            let _ = fs::remove_file(part);
        }
        error_of(error)
    })
}
