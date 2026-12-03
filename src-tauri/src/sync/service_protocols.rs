//! The protocols the session's endpoint serves beside `haex-sync/1`: the channels between
//! extensions (spec 057) and file access between devices (spec 056).

use std::sync::Arc;

use tauri::{AppHandle, Runtime};

use crate::error::Result;
use crate::extensions::host::ExtensionHost;
use crate::files::local::{known_places, OwnPlaces, Place};
use crate::files::peer::serve::storage::StorageOpener;
use crate::files::peer::serve::ServeContext;
use crate::state::AppState;
use crate::sync::endpoint::Protocols;
use crate::sync::keys::DeviceKeys;
use crate::vault_events::VaultChanges;
use crate::vault_gate::VaultDb;

/// The extension host whose channels the endpoint serves, and a handle on the open vault for
/// their lookups.
pub struct PeerDeps {
    pub host: Arc<ExtensionHost>,
    pub db: VaultDb,
}

/// A handle on the open vault, haex-vault's own places and this device's `vault_device_uuid`, for
/// `haex-files/1`.
pub struct FilesDeps {
    pub db: VaultDb,
    /// The vault's changes, which the shares this device serves follow.
    pub changes: VaultChanges,
    pub own: OwnPlaces,
    pub known: Vec<Place>,
    pub device: String,
    /// Opens the storages the shares this device serves lie in (T081).
    pub storages: StorageOpener,
}

/// What serving files needs, when this device is known to its vault as `device`.
pub fn files_deps<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    device: Option<uuid::Uuid>,
) -> Result<Option<FilesDeps>> {
    let Some(device) = device else {
        log::warn!("files: this device is not known to its vault, it serves no files");
        return Ok(None);
    };
    Ok(Some(FilesDeps {
        db: state.database()?,
        changes: state.vault_changes().clone(),
        own: OwnPlaces::from_app(app),
        known: known_places(app),
        device: device.to_string(),
        storages: crate::files::browser_commands::storage_opener(app),
    }))
}

/// The handler of `haex-ext-peer/1` for the endpoint (spec 057 research R1), when the session has
/// an extension host.
pub fn peer_protocols<R: Runtime>(
    peers: Option<PeerDeps>,
    keys: &DeviceKeys,
    vault: [u8; 32],
    app: &AppHandle<R>,
) -> (
    Protocols,
    Option<Arc<crate::extensions::peers::admission::PeerContext>>,
) {
    use crate::extensions::commands::frames::WindowEmitter;
    use crate::extensions::peers::admission::{PeerContext, PeerProtocol};
    use crate::extensions::peers::channel::Frames;

    let Some(PeerDeps { host, db }) = peers else {
        return (Protocols::default(), None);
    };
    let ctx = Arc::new(PeerContext {
        keys: keys.clone(),
        vault,
        db,
        frames: Frames::new(Arc::new(WindowEmitter(app.clone())), &host),
    });
    let handler = Arc::clone(&ctx);
    let protocols = Protocols::default().with(crate::sync::wire::EXT_PEER_ALPN, move |tasks| {
        PeerProtocol::new(handler, tasks)
    });
    (protocols, Some(ctx))
}

/// `protocols` with the handler of `haex-files/1` (spec 056 research R5), when the session
/// serves files, and what its own links to other devices prove themselves with.
pub fn file_protocols(
    protocols: Protocols,
    files: Option<FilesDeps>,
    keys: &DeviceKeys,
    vault: [u8; 32],
) -> (Protocols, Option<Arc<ServeContext>>) {
    use crate::files::peer::serve::FilesProtocol;

    let Some(FilesDeps {
        db,
        changes,
        own,
        known,
        device,
        storages,
    }) = files
    else {
        return (protocols, None);
    };
    let mut ctx = ServeContext::new(keys.clone(), vault, db, own, known, device);
    ctx.changes = changes;
    ctx.storages = Some(storages);
    let ctx = Arc::new(ctx);
    let handler = Arc::clone(&ctx);
    let protocols = protocols.with(crate::sync::wire::FILES_ALPN, move |tasks| {
        FilesProtocol::new(handler, tasks)
    });
    (protocols, Some(ctx))
}

/// `protocols` with the handler of `haex-link-resume/1` (spec 106 research R4), which continues a
/// link a new device broke off, and the events it reports. The events go nowhere until the session
/// sets their sink.
pub fn resume_protocols(
    protocols: Protocols,
    replica: &Arc<crate::sync::replica::Replica>,
    keys: &DeviceKeys,
    vault: [u8; 32],
) -> (
    Protocols,
    Arc<crate::sync::link::resume_protocol::ResumeEvents>,
    Arc<crate::sync::link::resume_host::ResumeHost>,
) {
    use crate::sync::link::resume_host::ResumeHost;
    use crate::sync::link::resume_protocol::{ResumeEvents, ResumeProtocol};

    let host = Arc::new(ResumeHost::new(Arc::clone(replica), keys.clone(), vault));
    let events = Arc::new(ResumeEvents::default());
    let sink = Arc::clone(&events);
    let handler = Arc::clone(&host);
    let protocols = protocols.with(crate::sync::wire::LINK_RESUME_ALPN, move |tasks| {
        ResumeProtocol::new(handler, tasks, sink)
    });
    (protocols, events, host)
}
