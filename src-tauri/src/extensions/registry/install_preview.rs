use super::{preview_of, InstallPreview};
use crate::error::Result;
use crate::extensions::backend;
use crate::extensions::bundle::{verify_bundle, Manifest};
use crate::storage::query::Query;

/// Reads and verifies `bytes` and builds the preview; a refused bundle is a preview with `error`.
pub fn install_preview(q: &mut impl Query, bytes: &[u8]) -> Result<InstallPreview> {
    let bundle = match verify_bundle(bytes) {
        Ok(bundle) => bundle,
        Err(rejection) => return Ok(InstallPreview::refused(rejection)),
    };
    let manifest = match Manifest::from_verified(&bundle) {
        Ok(manifest) => manifest,
        Err(rejection) => return Ok(InstallPreview::refused(rejection)),
    };
    if let Err(rejection) = backend::install_check::check_bundle(&bundle, &manifest) {
        return Ok(InstallPreview::refused(rejection));
    }
    preview_of(q, &bundle, &manifest)
}
