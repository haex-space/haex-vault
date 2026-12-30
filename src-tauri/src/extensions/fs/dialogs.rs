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
//!
//! A picker waits for a person. Inside a backend's host call that wait runs in
//! `blocking::user_wait`, so the invocation's clock stands still for it and the call ends at the
//! user-wait bound. The operating system's picker is not withdrawn: when the call ends first, the
//! picker stays open until the person closes it, and its answer is dropped.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_dialog::DialogExt;

use super::folder_requests::{Asker, Purpose, FOLDER_WAIT};
use super::{resolve, touches_denied, Access, FsEnvironment, Reach};
use crate::extensions::bridge::blocking::user_wait;
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::commands::frames::WindowEmitter;
use crate::extensions::error::{BridgeError, ExtensionErrorCode};
use crate::files::picked::{self, PickedFile};
use crate::shared_files::{self, Incoming, SharedFiles};
use crate::state::AppState;

mod names;
mod picking;
mod remembered;
mod viewer;

use names::{free_name, safe_name, within_budget, MAX_SAVE_FILES};
pub use picking::{select_file, select_folder};
pub use viewer::{open_file, prune_scratch, show_image};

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
    /// Who asks for a folder, and what for: haex-vault's own folder dialog names both.
    pub asker: Option<Asker>,
    pub purpose: Purpose,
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

    /// haex-vault's own dialog in its window (spec 131). Mobile systems have no folder choice (spec
    /// 043 FR-016); `select_folder` and `save_files` answer "not available" before they get here.
    fn pick_folder(&self, request: DialogRequest) -> Option<PathBuf> {
        let host = self.0.try_state::<AppState>()?.extensions();
        let asker = request.asker?;
        let (frame, page) = (asker.frame.clone(), asker.page);
        host.folder_requests.ask(
            &WindowEmitter(self.0.clone()),
            asker,
            request.purpose,
            request.title.as_deref(),
            request.default_path.as_deref(),
            FOLDER_WAIT,
            || host.frames.get(&frame).is_some_and(|s| s.still_shows(page)),
        )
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
        ..DialogRequest::default()
    };
    let Some(chosen) = user_wait(|| environment.dialogs.save(request)) else {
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
        default_path: remembered::start_folder(ctx, &environment, None),
        asker: Some(remembered::asker(ctx)),
        purpose: Purpose::Save {
            count: decoded.len(),
        },
        ..DialogRequest::default()
    };
    let Some(chosen) = user_wait(|| environment.dialogs.pick_folder(request)) else {
        return Ok(Value::Null);
    };
    let folder = resolve(&chosen.to_string_lossy())?;
    // Only direct children are written, so the folder itself may hold a protected place.
    if touches_denied(&environment, &folder, Reach::Path) {
        return Err(super::protected());
    }
    remembered::remember(ctx, &folder);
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

#[cfg(test)]
#[path = "dialogs_tests.rs"]
mod tests;
