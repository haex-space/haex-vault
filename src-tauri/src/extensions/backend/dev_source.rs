//! The component of a development frame (issue #1621): the file in the project folder the
//! developer loaded, read again on every call, so a rebuilt component runs without an install.
//!
//! Only a frame of a registered development version gets here (`FrameSource::DevServer`), and only
//! while developer mode is on. The file is not signed, so nothing is verified; the limits and the
//! checks of every host call are those of an installed backend. The messages say what is wrong
//! with the build, because the one who reads them is the developer.

use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use super::error::InvocationError;
use super::install_check::SUPPORTED_WORLDS;
use super::limits::RunBounds;
use super::runtime::{PrepareError, Prepared};
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::bundle::manifest::BackendDecl;
use crate::extensions::dev::{self, DevProject};

/// The folder whose files the development server serves at its root and the build puts at the root
/// of the bundle, as in Vite and Nuxt. `backend.component` is a path in it.
const PUBLIC_DIR: &str = "public";

fn failure(message: &str) -> InvocationError {
    InvocationError::BackendFailure(message.to_owned())
}

/// The project of the frame and its `backend` block, as the folder reads now.
pub fn declared(ctx: &CallContext) -> Result<(DevProject, BackendDecl), InvocationError> {
    let (id, device) = (ctx.session.extension_id, ctx.device);
    let registration = ctx
        .db
        .read_blocking(move |q| Ok(dev::start(q, id, device).ok()))
        .map_err(|_| failure("the backend cannot be read"))?
        .ok_or(InvocationError::Cancelled)?;
    let project = dev::current_project(&registration).map_err(|_| {
        failure("the manifest of the project cannot be used; load the project again")
    })?;
    let declared = project
        .manifest
        .backend
        .clone()
        .ok_or(InvocationError::NoBackend)?;
    Ok((project, declared))
}

/// The compiled component of the project; compiled again only when the file changed.
pub fn load(ctx: &CallContext, bounds: &RunBounds) -> Result<Arc<Prepared>, InvocationError> {
    let (project, declared) = declared(ctx)?;
    if !SUPPORTED_WORLDS.contains(&declared.world.as_str()) {
        return Err(failure(
            "haex-vault does not know the interface version of the backend",
        ));
    }
    let file = project.path.join(PUBLIC_DIR).join(&declared.component);
    let bytes = read_component(&file, bounds.max_component)?;
    ctx.host
        .backends()
        .prepare_latest(ctx.session.extension_id, &bytes)
        .map_err(|error| match error {
            PrepareError::Invalid => failure("the backend is not a valid component"),
            PrepareError::DoesNotFit => failure("the backend does not fit its interface"),
        })
}

fn read_component(file: &Path, max: usize) -> Result<Vec<u8>, InvocationError> {
    let missing = || failure("the project has no component file in its public folder");
    // Asked before the open, so that no device is opened.
    if !std::fs::metadata(file).is_ok_and(|found| found.is_file()) {
        return Err(missing());
    }
    let mut bytes = Vec::new();
    open_regular(file)
        .and_then(|open| open.take(max as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| missing())?;
    if bytes.len() > max {
        return Err(failure("the component file is too large"));
    }
    Ok(bytes)
}

/// Opens `file` without waiting and refuses what is not a regular file, so a pipe that took its
/// place after the check before cannot hold the call.
fn open_regular(file: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let open = options.open(file)?;
    if !open.metadata()?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok(open)
}

#[cfg(test)]
#[path = "dev_source_tests.rs"]
mod tests;
