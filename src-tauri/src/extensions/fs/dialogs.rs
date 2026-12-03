//! The dialogs of the filesystem API (spec 017, US9, FR-048, research R19 steps 4 and 5): what the
//! user chooses becomes a choice of the frame that asked, for exactly that file or folder, reading
//! when opening and reading and writing when saving, until the frame closes. `save_file` writes in
//! the same call, and `save_files` writes several files into one folder the user chose; `open_file`
//! and `show_image` hand a copy in haex-vault's scratch folder, named only by its file name, to the
//! system's viewer.
//!
//! The open and save dialogs hand over a chosen file ([`PickedFile`], spec 043 FR-022): a path on a
//! desktop, a `content://` address of a document provider on Android. The frame gets what the
//! system named; for an address it reads and writes exactly that document through the file plugin
//! and never learns a path.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_dialog::DialogExt;

use super::{resolve, touches_denied, Access, FsEnvironment, Reach};
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::error::{BridgeError, ExtensionErrorCode};
use crate::files::picked::{self, PickedFile};
use crate::shared_files::{self, Incoming, SharedFiles};

pub const MODULE: &str = module_path!();

/// What a file dialog asks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DialogRequest {
    pub title: Option<String>,
    /// A folder to start in, or a file name to suggest when saving.
    pub default_path: Option<String>,
    /// File type filters: a name and its extensions.
    pub filters: Vec<(String, Vec<String>)>,
    pub multiple: bool,
}

/// The system's file dialogs and viewer. haex-vault's own is [`TauriDialogs`]; tests use a fake.
pub trait FileDialogs: Send + Sync {
    fn save(&self, request: DialogRequest) -> Option<PickedFile>;
    fn pick_folder(&self, request: DialogRequest) -> Option<PathBuf>;
    fn pick_files(&self, request: DialogRequest) -> Option<Vec<PickedFile>>;
    /// Opens `path` with the system's default program.
    fn open(&self, path: &Path) -> Result<(), String>;
    /// Offers a pass file to Wallet: the import dialog opens and the person confirms there.
    fn offer_pass(&self, name: &str, data: &[u8]) -> Result<(), String>;
}

/// The dialogs of tauri-plugin-dialog and the viewer of tauri-plugin-opener.
pub struct TauriDialogs<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> TauriDialogs<R> {
    fn builder(&self, request: &DialogRequest) -> tauri_plugin_dialog::FileDialogBuilder<R> {
        let mut builder = self.0.dialog().file();
        if let Some(title) = &request.title {
            builder = builder.set_title(title);
        }
        for (name, extensions) in &request.filters {
            let extensions: Vec<&str> = extensions.iter().map(String::as_str).collect();
            builder = builder.add_filter(name, &extensions);
        }
        builder
    }
}

impl<R: Runtime> FileDialogs for TauriDialogs<R> {
    fn save(&self, request: DialogRequest) -> Option<PickedFile> {
        let mut builder = self.builder(&request);
        if let Some(default) = &request.default_path {
            let default = Path::new(default);
            match (default.parent(), default.file_name()) {
                (Some(dir), Some(name)) if default.is_absolute() => {
                    builder = builder
                        .set_directory(dir)
                        .set_file_name(name.to_string_lossy());
                }
                _ => builder = builder.set_file_name(default.to_string_lossy()),
            }
        }
        Some(PickedFile(builder.blocking_save_file()?.to_string()))
    }

    #[cfg(desktop)]
    fn pick_folder(&self, request: DialogRequest) -> Option<PathBuf> {
        let mut builder = self.builder(&request);
        if let Some(dir) = &request.default_path {
            builder = builder.set_directory(dir);
        }
        builder.blocking_pick_folder()?.into_path().ok()
    }

    /// Mobile systems have no folder picker (spec 043 FR-016); `select_folder` answers "not
    /// available" before it gets here.
    #[cfg(mobile)]
    fn pick_folder(&self, _request: DialogRequest) -> Option<PathBuf> {
        None
    }

    fn pick_files(&self, request: DialogRequest) -> Option<Vec<PickedFile>> {
        let mut builder = self.builder(&request);
        if let Some(dir) = &request.default_path {
            builder = builder.set_directory(dir);
        }
        let chosen = if request.multiple {
            builder.blocking_pick_files()?
        } else {
            vec![builder.blocking_pick_file()?]
        };
        Some(
            chosen
                .into_iter()
                .map(|p| PickedFile(p.to_string()))
                .collect(),
        )
    }

    #[cfg(desktop)]
    fn open(&self, path: &Path) -> Result<(), String> {
        use tauri_plugin_opener::OpenerExt;
        self.0
            .opener()
            .open_path(path.to_string_lossy(), None::<&str>)
            .map_err(|e| e.to_string())
    }

    #[cfg(mobile)]
    fn open(&self, _path: &Path) -> Result<(), String> {
        Err("no viewer on this platform".to_owned())
    }

    /// A copy in the folder of shared files, parked like one of the share target; the window takes
    /// it, queues it for the import dialog and opens Wallet (`useSharedFile`).
    fn offer_pass(&self, name: &str, data: &[u8]) -> Result<(), String> {
        if data.len() as u64 > shared_files::MAX_BYTES {
            return Err("file too large for Wallet".to_owned());
        }
        let shared = self
            .0
            .try_state::<SharedFiles>()
            .ok_or("no folder for shared files")?;
        std::fs::create_dir_all(shared.directory()).map_err(|e| e.to_string())?;
        let path = shared
            .directory()
            .join(format!("{}.pkpass", uuid::Uuid::new_v4()));
        std::fs::write(&path, data).map_err(|e| {
            let _ = std::fs::remove_file(&path);
            e.to_string()
        })?;
        let incoming = Incoming {
            path: path.to_string_lossy().into_owned(),
            name: name.to_owned(),
            mime: "application/vnd.apple.pkpass".to_owned(),
        };
        // `park` removes the copy when it refuses it (too large, list full).
        shared
            .park(incoming)
            .ok_or("Wallet did not take the file")?;
        // The file is queued already and the window takes it on its next `shared_files_take`.
        if let Err(error) = self.0.emit(shared_files::EVENT, ()) {
            log::warn!("extensions: the shared-files event of a pass was not sent: {error}");
        }
        Ok(())
    }
}

fn invalid(message: &str) -> BridgeError {
    BridgeError::new(ExtensionErrorCode::Validation, message)
}

fn failed(message: impl Into<String>) -> BridgeError {
    BridgeError::new(ExtensionErrorCode::Filesystem, message)
}

fn text(params: &Value, name: &str) -> Option<String> {
    params.get(name).and_then(Value::as_str).map(str::to_owned)
}

/// The bytes of `data`, an array of byte values as the SDK sends them.
fn bytes(params: &Value, max: usize) -> Result<Vec<u8>, BridgeError> {
    let values = params
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("data must be an array of bytes"))?;
    if values.len() > max {
        return Err(BridgeError::new(
            ExtensionErrorCode::LimitExceeded,
            "data too large",
        ));
    }
    values
        .iter()
        .map(|v| {
            v.as_u64()
                .and_then(|b| u8::try_from(b).ok())
                .ok_or_else(|| invalid("data must be an array of bytes"))
        })
        .collect()
}

/// A chosen file as the system named it: a path, or a document of a provider that has none.
enum Chosen {
    Path(PathBuf),
    Document(PickedFile),
}

fn classify(environment: &FsEnvironment, file: PickedFile) -> Result<Chosen, BridgeError> {
    match picked::resolve(environment.opener.as_ref(), &file) {
        Ok(tauri_plugin_fs::FilePath::Path(path)) => Ok(Chosen::Path(path)),
        Ok(tauri_plugin_fs::FilePath::Url(_)) => Ok(Chosen::Document(file)),
        Err(error) => Err(invalid(&error.to_string())),
    }
}

/// The error of reading or writing a chosen document, for the frame.
pub(super) fn document_failed(error: crate::error::HaexError) -> BridgeError {
    failed(error.to_string())
}

/// The largest answer of the caller, which also bounds what it may hand over.
fn max_bytes(ctx: &CallContext) -> Result<usize, BridgeError> {
    let id = ctx.session.extension_id;
    let limits = ctx
        .db
        .read_blocking(move |q| crate::extensions::sql::exec::limits_of(q, id))
        .map_err(|_| BridgeError::new(ExtensionErrorCode::Database, "database unavailable"))?;
    Ok(usize::try_from(limits.max_response_bytes).unwrap_or(usize::MAX))
}

/// `{data, defaultPath?, title?, filters?: [{name, extensions}]}` → `{path, success}` or `null`
/// when the user cancels; the chosen file may then be read and written by this frame.
pub fn save_file(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let environment = ctx.host.fs.environment()?;
    let data = bytes(params, max_bytes(ctx)?)?;
    let filters = params
        .get("filters")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|f| {
                    let name = f.get("name")?.as_str()?.to_owned();
                    let extensions = f
                        .get("extensions")?
                        .as_array()?
                        .iter()
                        .filter_map(|e| e.as_str().map(str::to_owned))
                        .collect();
                    Some((name, extensions))
                })
                .collect()
        })
        .unwrap_or_default();
    let request = DialogRequest {
        title: text(params, "title"),
        default_path: text(params, "defaultPath"),
        filters,
        multiple: false,
    };
    let Some(chosen) = environment.dialogs.save(request) else {
        return Ok(Value::Null);
    };
    let chosen = match classify(&environment, chosen)? {
        Chosen::Path(path) => path,
        Chosen::Document(file) => {
            picked::write(environment.opener.as_ref(), &file, &data).map_err(document_failed)?;
            ctx.host
                .fs
                .grant_document(&ctx.session.frame, file.clone(), Access::Write);
            return Ok(json!({ "path": file.0, "success": true }));
        }
    };
    let path = resolve(&chosen.to_string_lossy())?;
    if touches_denied(&environment, &path, Reach::Path) {
        return Err(super::protected());
    }
    std::fs::write(&path, data).map_err(|e| failed(format!("write failed: {e}")))?;
    ctx.host
        .fs
        .grant(&ctx.session.frame, path.clone(), Access::Write, Reach::Path);
    Ok(json!({ "path": path.to_string_lossy(), "success": true }))
}

/// The most files one `save_files` call writes.
const MAX_SAVE_FILES: usize = 200;

/// The most bytes all files of one `save_files` call hold together (the limit of the extension
/// bounds each file alone).
const MAX_SAVE_TOTAL_BYTES: usize = 512 * 1024 * 1024;

/// The longest name `safe_name` returns, in bytes; room is left for the ` (n)` of `free_name`
/// below the 255 bytes most file systems allow.
const MAX_NAME_BYTES: usize = 200;

/// The longest ending that stays when `safe_name` cuts a name; a longer one is no ending.
const MAX_ENDING_BYTES: usize = 20;

/// `total` plus `added` bytes, or `None` when that is more than one `save_files` call may write.
fn within_budget(total: usize, added: usize) -> Option<usize> {
    total
        .checked_add(added)
        .filter(|sum| *sum <= MAX_SAVE_TOTAL_BYTES)
}

/// A character that a name must not hold: a control character, one that Windows refuses in a name
/// (`:` also opens an alternate data stream there), or one that reorders the text around it.
fn forbidden_in_name(c: char) -> bool {
    c.is_control()
        || matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*' | '\\')
        || matches!(
            c,
            '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

/// Whether Windows takes `name` for a device (`CON`, `NUL.txt`, `COM1`, ...).
fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
        })
}

/// `name` cut to `MAX_NAME_BYTES`: the stem is shortened (at a character), the ending stays.
fn shortened(name: String) -> String {
    if name.len() <= MAX_NAME_BYTES {
        return name;
    }
    let path = Path::new(&name);
    let ending = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .filter(|e| e.len() <= MAX_ENDING_BYTES);
    let stem = match &ending {
        Some(ending) => &name[..name.len() - ending.len() - 1],
        None => &name[..],
    };
    let room = MAX_NAME_BYTES - ending.as_ref().map_or(0, |e| e.len() + 1);
    let cut = (0..=room)
        .rev()
        .find(|at| stem.is_char_boundary(*at))
        .unwrap_or(0);
    let stem = stem[..cut].trim_end_matches(['.', ' ']);
    let stem = if stem.is_empty() { "_" } else { stem };
    match ending {
        Some(ending) => format!("{stem}.{ending}"),
        None => stem.to_owned(),
    }
}

/// `name` reduced to a plain file name that every system accepts: no folders, no character a
/// system refuses or that reorders text, no trailing dot or space, no device name of Windows
/// (prefixed with `_`), no leading dot (prefixed with `_`, so an extension cannot create a hidden
/// configuration file such as `.bashrc`), at most `MAX_NAME_BYTES` bytes. `None` when nothing is
/// left.
fn safe_name(name: &str) -> Option<String> {
    let plain = Path::new(name).file_name()?.to_string_lossy().into_owned();
    let cleaned: String = plain
        .chars()
        .map(|c| if forbidden_in_name(c) { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim_end_matches(['.', ' ']);
    if cleaned.is_empty() {
        return None;
    }
    let named = if cleaned.starts_with('.') || is_device_name(cleaned) {
        format!("_{cleaned}")
    } else {
        cleaned.to_owned()
    };
    Some(shortened(named))
}

/// `name`, or `name (2)`, `name (3)`, ... before the last ending, the first one `taken` does not
/// know.
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_owned();
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map_or(name.to_owned(), |s| s.to_string_lossy().into_owned());
    let ending = path.extension().map(|e| e.to_string_lossy().into_owned());
    let mut n: u32 = 2;
    loop {
        let candidate = match &ending {
            Some(ending) => format!("{stem} ({n}).{ending}"),
            None => format!("{stem} ({n})"),
        };
        if !taken(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Writes `data` into a new file; an existing one is never touched. A file that could not be
/// written completely is removed again, as far as that works.
fn write_new(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let written = file.write_all(data);
    drop(file);
    if written.is_err() {
        let _ = std::fs::remove_file(path);
    }
    written
}

/// `{files: [{fileName, data (base64)}], title?}` -> `{folder, saved: [{fileName, path}], failed:
/// [{fileName, error}]}`, or `null` when the user cancels. The user chooses one folder; each file
/// goes straight into it. The frame gets no access to the folder: the files are written here, in
/// the same call.
///
/// Every entry is checked before the dialog opens, so an invalid one writes nothing. The limit
/// of the extension (`max_bytes`) holds for each file, `MAX_SAVE_TOTAL_BYTES` for the whole call.
/// A name is cleaned by `safe_name` (a leading dot or a device name of Windows gets a `_`) and,
/// when the folder holds it already or an earlier entry took it, numbered; this ignores case, so
/// it holds on case-insensitive systems too. An existing file is never overwritten. A file that
/// cannot be written lands in `failed` with its cleaned requested name, not the numbered one; the
/// others are still written and the answer is `Ok`.
pub fn save_files(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    BridgeError::unless(crate::platform::capabilities().folder_pick)?;
    let environment = ctx.host.fs.environment()?;
    let files = params
        .get("files")
        .and_then(Value::as_array)
        .filter(|files| !files.is_empty() && files.len() <= MAX_SAVE_FILES)
        .ok_or_else(|| {
            invalid(&format!(
                "files must hold between 1 and {MAX_SAVE_FILES} entries"
            ))
        })?;
    let max = max_bytes(ctx)?;
    let too_large = |what: &str| BridgeError::new(ExtensionErrorCode::LimitExceeded, what);
    // Everything is read before the dialog opens, so an invalid entry writes nothing.
    let mut decoded = Vec::with_capacity(files.len());
    let mut total = 0;
    for (index, file) in files.iter().enumerate() {
        let name = file
            .get("fileName")
            .and_then(Value::as_str)
            .and_then(safe_name)
            .ok_or_else(|| invalid(&format!("files[{index}].fileName must name a file")))?;
        let encoded = file
            .get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid(&format!("files[{index}].data must be base64")))?;
        // Checked before decoding, so an oversized string is never expanded.
        if encoded.len() > max / 3 * 4 + 4 {
            return Err(too_large("data too large"));
        }
        let data = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|_| invalid(&format!("files[{index}].data must be base64")))?;
        if data.len() > max {
            return Err(too_large("data too large"));
        }
        total = within_budget(total, data.len()).ok_or_else(|| too_large("files too large"))?;
        decoded.push((name, data));
    }
    let request = DialogRequest {
        title: text(params, "title"),
        ..DialogRequest::default()
    };
    let Some(chosen) = environment.dialogs.pick_folder(request) else {
        return Ok(Value::Null);
    };
    let folder = resolve(&chosen.to_string_lossy())?;
    // Only direct children are written, so the folder itself may hold a protected place.
    if touches_denied(&environment, &folder, Reach::Path) {
        return Err(super::protected());
    }
    // Lowercase, so a name differing only in case counts as taken (macOS and Windows).
    let mut used = HashSet::new();
    if let Ok(entries) = std::fs::read_dir(&folder) {
        for entry in entries.filter_map(Result::ok) {
            used.insert(entry.file_name().to_string_lossy().to_lowercase());
        }
    }
    let (mut written, mut not_written) = (Vec::new(), Vec::new());
    for (name, data) in decoded {
        let final_name = free_name(&name, |candidate| used.contains(&candidate.to_lowercase()));
        used.insert(final_name.to_lowercase());
        let path = folder.join(&final_name);
        if touches_denied(&environment, &path, Reach::Path) {
            return Err(super::protected());
        }
        match write_new(&path, &data) {
            Ok(()) => {
                written.push(json!({ "fileName": final_name, "path": path.to_string_lossy() }));
            }
            Err(error) => {
                not_written.push(json!({ "fileName": name, "error": error.to_string() }));
            }
        }
    }
    Ok(json!({ "folder": folder.to_string_lossy(), "saved": written, "failed": not_written }))
}

/// A fresh folder in haex-vault's scratch place and `name` reduced to a plain file name in it.
fn scratch_file(scratch: &Path, name: &str) -> Result<PathBuf, BridgeError> {
    let name = Path::new(name)
        .file_name()
        .ok_or_else(|| invalid("fileName must name a file"))?;
    let dir = scratch.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).map_err(|e| failed(format!("scratch folder: {e}")))?;
    Ok(dir.join(name))
}

/// Copies in the scratch place older than this are removed when haex-vault starts.
const SCRATCH_KEEP: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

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
const VIEWABLE: &[&str] = &[
    "pdf", "txt", "log", "md", "csv", "tsv", "json", "ics", "vcf", "epub", "odt", "ods", "odp",
    "odg", "docx", "xlsx", "pptx", "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff",
    "heic", "avif", "mp3", "m4a", "ogg", "oga", "opus", "wav", "flac", "mp4", "m4v", "webm", "mkv",
    "mov",
];

/// Whether the system's viewer may open a file named `name`. Also refused: `:` (an alternate data
/// stream on Windows), control characters, and a trailing dot or space, which Windows drops.
fn viewable(name: &str) -> bool {
    if name.chars().any(|c| c == ':' || c.is_control()) || name.ends_with(['.', ' ']) {
        return false;
    }
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIEWABLE.contains(&e.to_ascii_lowercase().as_str()))
}

/// The ending the viewer knows for a type a sender names; `None` for types it does not take.
fn viewable_extension(mime: &str) -> Option<&'static str> {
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
fn viewer_name(name: &str, mime: Option<&str>) -> String {
    if viewable(name) {
        return name.to_owned();
    }
    match mime.and_then(viewable_extension) {
        Some(extension) => format!("{}.{extension}", name.trim_end_matches(['.', ' '])),
        None => name.to_owned(),
    }
}

/// Whether the file is a pass file (Apple Wallet): by its ending or by its type.
fn is_pass(name: &str, mime: Option<&str>) -> bool {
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
fn image_extension(mime: &str) -> Option<&'static str> {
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

/// `{title?, defaultPath?}` → the chosen folder or `null`; this frame may read in it.
pub fn select_folder(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    BridgeError::unless(crate::platform::capabilities().folder_pick)?;
    let environment = ctx.host.fs.environment()?;
    let request = DialogRequest {
        title: text(params, "title"),
        default_path: text(params, "defaultPath"),
        ..DialogRequest::default()
    };
    let Some(chosen) = environment.dialogs.pick_folder(request) else {
        return Ok(Value::Null);
    };
    let path = resolve(&chosen.to_string_lossy())?;
    if touches_denied(&environment, &path, Reach::Tree) {
        return Err(super::protected());
    }
    ctx.host
        .fs
        .grant(&ctx.session.frame, path.clone(), Access::Read, Reach::Tree);
    Ok(json!(path.to_string_lossy()))
}

/// `{title?, defaultPath?, filters?: [[name, [extensions]]], multiple?}` → the chosen files or
/// `null`; this frame may read them.
pub fn select_file(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let environment = ctx.host.fs.environment()?;
    let filters = params
        .get("filters")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|f| {
                    let pair = f.as_array()?;
                    let name = pair.first()?.as_str()?.to_owned();
                    let extensions = pair
                        .get(1)?
                        .as_array()?
                        .iter()
                        .filter_map(|e| e.as_str().map(str::to_owned))
                        .collect();
                    Some((name, extensions))
                })
                .collect()
        })
        .unwrap_or_default();
    let request = DialogRequest {
        title: text(params, "title"),
        default_path: text(params, "defaultPath"),
        filters,
        multiple: params.get("multiple").and_then(Value::as_bool) == Some(true),
    };
    let Some(chosen) = environment.dialogs.pick_files(request) else {
        return Ok(Value::Null);
    };
    let mut paths = Vec::with_capacity(chosen.len());
    for file in chosen {
        let file = match classify(&environment, file)? {
            Chosen::Path(path) => path,
            Chosen::Document(file) => {
                ctx.host
                    .fs
                    .grant_document(&ctx.session.frame, file.clone(), Access::Read);
                paths.push(file.0);
                continue;
            }
        };
        let path = resolve(&file.to_string_lossy())?;
        if touches_denied(&environment, &path, Reach::Path) {
            return Err(super::protected());
        }
        ctx.host
            .fs
            .grant(&ctx.session.frame, path.clone(), Access::Read, Reach::Path);
        paths.push(path.to_string_lossy().into_owned());
    }
    Ok(json!(paths))
}

#[cfg(test)]
#[path = "dialogs_tests.rs"]
mod tests;
