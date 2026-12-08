//! Handing files to the system's viewer: the scratch copies, which types the viewer may open, and the open and show-image calls.

use super::{bytes, failed, invalid, max_bytes, text};
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::error::{BridgeError, ExtensionErrorCode};
use base64::Engine;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// A fresh folder in haex-vault's scratch place and `name` reduced to a plain file name in it.
pub(super) fn scratch_file(scratch: &Path, name: &str) -> Result<PathBuf, BridgeError> {
    let name = Path::new(name)
        .file_name()
        .ok_or_else(|| invalid("fileName must name a file"))?;
    let dir = scratch.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).map_err(|e| failed(format!("scratch folder: {e}")))?;
    Ok(dir.join(name))
}

/// Copies in the scratch place older than this are removed when haex-vault starts.
pub(super) const SCRATCH_KEEP: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// Removes the copies an earlier start handed to the viewer, so files of the user do not pile up
/// in haex-vault's cache. Recent ones stay: another haex-vault process may have just opened them.
pub fn prune_scratch(scratch: &Path) {
    let Ok(entries) = std::fs::read_dir(scratch) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|time| time.elapsed().is_ok_and(|age| age > SCRATCH_KEEP));
        if old && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if let Err(error) = std::fs::remove_dir_all(entry.path()) {
                log::warn!("extensions: an old opened copy stays: {error}");
            }
        }
    }
}

/// File types the system's viewer may open for an extension: documents, pictures and media.
/// Anything else could be a program or a script the system would run (`.exe`, `.bat`, `.desktop`,
/// `.command`, a document with macros); a page (`.html`, `.svg`) would run scripts with access to
/// local files.
pub(super) const VIEWABLE: &[&str] = &[
    "pdf", "txt", "log", "md", "csv", "tsv", "json", "ics", "vcf", "epub", "odt", "ods", "odp",
    "odg", "docx", "xlsx", "pptx", "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff",
    "heic", "avif", "mp3", "m4a", "ogg", "oga", "opus", "wav", "flac", "mp4", "m4v", "webm", "mkv",
    "mov",
];

/// Whether the system's viewer may open a file named `name`. Also refused: `:` (an alternate data
/// stream on Windows), control characters, and a trailing dot or space, which Windows drops.
pub(super) fn viewable(name: &str) -> bool {
    if name.chars().any(|c| c == ':' || c.is_control()) || name.ends_with(['.', ' ']) {
        return false;
    }
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIEWABLE.contains(&e.to_ascii_lowercase().as_str()))
}

/// The ending the viewer knows for a type a sender names; `None` for types it does not take.
pub(super) fn viewable_extension(mime: &str) -> Option<&'static str> {
    let mime = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    Some(match mime.as_str() {
        "application/pdf" => "pdf",
        "text/plain" => "txt",
        "text/markdown" => "md",
        "text/csv" => "csv",
        "text/tab-separated-values" => "tsv",
        "application/json" => "json",
        "text/calendar" => "ics",
        "text/vcard" | "text/x-vcard" => "vcf",
        "application/epub+zip" => "epub",
        "application/vnd.oasis.opendocument.text" => "odt",
        "application/vnd.oasis.opendocument.spreadsheet" => "ods",
        "application/vnd.oasis.opendocument.presentation" => "odp",
        "application/vnd.oasis.opendocument.graphics" => "odg",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => "pptx",
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        "image/heic" => "heic",
        "image/avif" => "avif",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/ogg" => "ogg",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/flac" => "flac",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "video/x-matroska" => "mkv",
        _ => return None,
    })
}

/// `name` as the viewer gets it: unchanged when its ending is viewable, otherwise the ending of
/// `mime` is added. The extension passes the type it knows and needs no list of endings.
pub(super) fn viewer_name(name: &str, mime: Option<&str>) -> String {
    if viewable(name) {
        return name.to_owned();
    }
    match mime.and_then(viewable_extension) {
        Some(extension) => format!("{}.{extension}", name.trim_end_matches(['.', ' '])),
        None => name.to_owned(),
    }
}

/// Whether the file is a pass file (Apple Wallet): by its ending or by its type.
pub(super) fn is_pass(name: &str, mime: Option<&str>) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pkpass"))
        || mime.is_some_and(|m| {
            m.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/vnd.apple.pkpass")
        })
}

/// `{data, fileName, mimeType?}`: the system's viewer opens a copy (FR-046), only of a document,
/// picture or media file ([`VIEWABLE`]). The ending of `mimeType` is used when the name has no
/// viewable ending. A pass file (`.pkpass`) does not go to a viewer: it is offered to Wallet, whose
/// import dialog the person confirms; `success` tells whether Wallet took it.
pub fn open_file(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let environment = ctx.host.fs.environment()?;
    let data = bytes(params, max_bytes(ctx)?)?;
    let name = text(params, "fileName").ok_or_else(|| invalid("fileName is missing"))?;
    let mime = text(params, "mimeType");
    if is_pass(&name, mime.as_deref()) {
        let shown = Path::new(&name)
            .file_name()
            .ok_or_else(|| invalid("fileName must name a file"))?
            .to_string_lossy()
            .into_owned();
        let offered = environment.dialogs.offer_pass(&shown, &data);
        if let Err(error) = &offered {
            log::warn!("extensions: Wallet did not take a pass file: {error}");
        }
        return Ok(json!({ "success": offered.is_ok() }));
    }
    let name = viewer_name(&name, mime.as_deref());
    if !viewable(&name) {
        return Err(invalid("this file type cannot be opened"));
    }
    let path = scratch_file(&environment.scratch, &name)?;
    std::fs::write(&path, data).map_err(|e| failed(format!("write failed: {e}")))?;
    let opened = environment.dialogs.open(&path);
    if let Err(error) = &opened {
        log::warn!("extensions: the viewer did not open a file: {error}");
    }
    Ok(json!({ "success": opened.is_ok() }))
}

/// The extension a `data:` URL of an image is stored with; other types are refused.
pub(super) fn image_extension(mime: &str) -> Option<&'static str> {
    match mime {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/bmp" => Some("bmp"),
        _ => None,
    }
}

/// `{dataUrl}` of an image: the system's viewer shows it.
pub fn show_image(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let environment = ctx.host.fs.environment()?;
    let url = text(params, "dataUrl").ok_or_else(|| invalid("dataUrl is missing"))?;
    let (header, payload) = url
        .strip_prefix("data:")
        .and_then(|rest| rest.split_once(','))
        .ok_or_else(|| invalid("dataUrl must be a data: URL"))?;
    let mime = header
        .strip_suffix(";base64")
        .ok_or_else(|| invalid("dataUrl must be base64"))?;
    let extension = image_extension(mime).ok_or_else(|| invalid("not an image"))?;
    let data = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|_| invalid("dataUrl is not valid base64"))?;
    if data.len() > max_bytes(ctx)? {
        return Err(BridgeError::new(
            ExtensionErrorCode::LimitExceeded,
            "image too large",
        ));
    }
    let path = scratch_file(&environment.scratch, &format!("image.{extension}"))?;
    std::fs::write(&path, data).map_err(|e| failed(format!("write failed: {e}")))?;
    let opened = environment.dialogs.open(&path);
    Ok(json!({ "success": opened.is_ok() }))
}
