//! Streams of big files for extensions (spec 109 FR-001 to FR-007, research R2, R3, R4): the host
//! opens the file once, after the authorization of `read_file`, and hands the frame an address on
//! the local media server, `<origin>/<extension-id>/<token>`, from which any range can be read with
//! `fetch` or by a video element. The server holds the open file, not its name, so the check stays
//! true for the life of the stream. A stream ends with `close_stream`, with its frame, with a
//! revoked permission and with a released drive.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{json, Value};
use uuid::Uuid;

use super::ops::{failed, invalid, path_param};
use super::{authorize_by, Access, Allowed, Reach};
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::error::{BridgeError, ExtensionErrorCode};
use crate::extensions::mime;
use crate::files::streaming_open::OpenFileSource;

pub const MODULE: &str = module_path!();

/// The most streams a frame holds at once; write sessions will count toward the same limit (FR-007).
pub const MAX_OPEN: usize = 16;

/// What a stream needs to end: whose it is, and what allowed it.
struct Stream {
    frame: String,
    extension_id: Uuid,
    allowed_by: Allowed,
    /// The real file, which a permission must still allow for the stream to go on.
    root: PathBuf,
}

/// The streams in the media server, by their token.
#[derive(Default)]
pub struct FileStreams {
    records: Mutex<HashMap<String, Stream>>,
    /// Held while a stream is opened, so parallel opens cannot pass the limit together.
    opening: Mutex<()>,
}

impl FileStreams {
    fn records(&self) -> MutexGuard<'_, HashMap<String, Stream>> {
        self.records.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets the stream `token` of `frame`; false when there is none of that frame.
    fn forget(&self, frame: &str, token: &str) -> bool {
        let mut records = self.records();
        if records
            .get(token)
            .is_some_and(|stream| stream.frame == frame)
        {
            records.remove(token);
            return true;
        }
        false
    }

    /// Forgets the streams of a closed frame; the server ends their addresses (`release_tab`).
    pub fn end_frame(&self, frame: &str) {
        let _opening = self.opening.lock().unwrap_or_else(PoisonError::into_inner);
        self.records().retain(|_, stream| stream.frame != frame);
    }

    /// Forgets the streams a permission allowed whose file `allowed` no longer grants their
    /// extension; returns their tokens, so the caller ends their addresses. A stream a dialog
    /// choice allowed ends with its frame instead.
    pub fn end_unless(&self, allowed: impl Fn(Uuid, &Path) -> bool) -> Vec<String> {
        let _opening = self.opening.lock().unwrap_or_else(PoisonError::into_inner);
        let mut ended = Vec::new();
        self.records().retain(|token, stream| {
            let keep =
                stream.allowed_by == Allowed::Choice || allowed(stream.extension_id, &stream.root);
            if !keep {
                ended.push(token.clone());
            }
            keep
        });
        ended
    }
}

#[cfg(unix)]
fn open_without_following(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        // A path can become a FIFO after authorization. O_NONBLOCK makes the descriptor check
        // below safe even for that race; it has no effect on regular-file reads.
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(windows)]
fn open_without_following(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // A link is opened as the link itself, which is not a regular file and is refused later.
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// Which file an open handle is: the device and the file on it.
#[cfg(unix)]
fn identity(file: &std::fs::File) -> std::io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata()?;
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(windows)]
fn identity(file: &std::fs::File) -> std::io::Result<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    // SAFETY: the structure is plain data, for which all zeroes is a valid value.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle belongs to `file`, which stays open for the whole call, and `info` is a
    // valid, writable structure the call only fills.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok((
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}

/// Opens `path`, the real target that was authorized, and checks that the open file is what was
/// authorized: the last component is not followed, the same file is reached by the path again
/// and the path still has the same real target. A link or a folder swapped in between
/// authorization and open is refused (R2).
fn open_verified(path: &Path) -> Result<std::fs::File, BridgeError> {
    // Windows refuses to open directories as files. Check the target first so the bridge reports
    // the same Validation error as read_file; descriptor checks below still close the race.
    if !std::fs::metadata(path)
        .map_err(|error| failed("open", error))?
        .is_file()
    {
        return Err(invalid("path is not a file"));
    }
    let file = open_without_following(path).map_err(|error| failed("open", error))?;
    if !file
        .metadata()
        .map_err(|error| failed("open", error))?
        .is_file()
    {
        return Err(invalid("path is not a file"));
    }
    let again = open_without_following(path).map_err(|error| failed("open", error))?;
    let same = identity(&file)
        .and_then(|first| identity(&again).map(|second| first == second))
        .map_err(|error| failed("open", error))?;
    let unchanged = crate::files::local::resolve(path).is_ok_and(|real| real == path);
    if !same || !unchanged {
        return Err(BridgeError::new(
            ExtensionErrorCode::PermissionDenied,
            "the file changed while it was opened",
        ));
    }
    Ok(file)
}

/// `{path}` → `{streamId, url, size, mimeType}`: opens the file for reading in the media server.
pub fn open_stream(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let raw = path_param(params, "path")?;
    if ctx
        .host
        .fs
        .document(&ctx.session.frame, raw, Access::Read)
        .is_some()
    {
        // ponytail: a chosen document streams with stage C (spec 109 US3).
        return Err(BridgeError::new(
            ExtensionErrorCode::NotSupported,
            "a chosen document cannot be streamed yet",
        ));
    }
    let frame = &ctx.session.frame;
    let streams = &ctx.host.fs.streams;
    let _opening = streams
        .opening
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    // An accepted bridge task can outlive frame close. Serialize this check and publication with
    // frame cleanup so a task cannot leave an address behind for a frame that has ended.
    if ctx.host.frames.get(frame).is_none() {
        return Err(BridgeError::new(
            ExtensionErrorCode::NotFound,
            "frame has ended",
        ));
    }
    let (path, allowed_by) = authorize_by(ctx, raw, Access::Read, Reach::Path)?;
    let media = ctx.host.fs.media()?;
    // Before anything is opened: a refused open leaves no file and no address behind (FR-013).
    if media.count_tab(frame) >= MAX_OPEN {
        return Err(BridgeError::new(
            ExtensionErrorCode::LimitExceeded,
            "too many open streams",
        ));
    }
    let file = open_verified(&path)?;
    let mime_type = mime::for_path(&path.to_string_lossy());
    let source = OpenFileSource::new(file, mime_type).map_err(|error| {
        if error.kind() == std::io::ErrorKind::InvalidInput {
            invalid("path is not a file")
        } else {
            failed("open", error)
        }
    })?;
    let size = source.size_at_opening();
    let url = media.register_scoped(
        frame,
        &ctx.session.extension_id.to_string(),
        path.clone(),
        Arc::new(source),
    );
    let token = url.rsplit('/').next().unwrap_or_default().to_owned();
    // Recorded last, so that a failure on the way leaves neither an open file nor an address.
    streams.records().insert(
        token.clone(),
        Stream {
            frame: frame.clone(),
            extension_id: ctx.session.extension_id,
            allowed_by,
            root: path,
        },
    );
    Ok(json!({ "streamId": token, "url": url, "size": size, "mimeType": mime_type }))
}

/// `{streamId}` → `null`: ends a stream of the calling frame. One that is unknown, belongs to
/// another frame or has ended answers `NotFound` and says nothing about other frames' streams.
pub fn close_stream(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let id = params
        .get("streamId")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("streamId must be a string"))?;
    let gone = || BridgeError::new(ExtensionErrorCode::NotFound, "no such stream");
    if !ctx.host.fs.streams.forget(&ctx.session.frame, id) {
        return Err(gone());
    }
    if ctx.host.fs.media()?.release(id) {
        Ok(Value::Null)
    } else {
        Err(gone())
    }
}

#[cfg(test)]
#[path = "streams_tests.rs"]
mod tests;
