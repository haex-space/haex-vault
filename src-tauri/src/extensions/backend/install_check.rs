//! What install checks of a backend (spec 110, FR-003, `contracts/manifest-backend.md`): the
//! interface version is one this host knows, and the component is a valid component of that world, and the run time it asks for is one this host
//! gives (spec 129).
//! The shape of the `backend` block was checked by `haex-bundle`.
//!
//! Nothing is kept: the component is compiled to see that it is valid and fits, and dropped. The
//! engine of the host is not needed, and none is started, so installing an extension does not
//! start a runtime (research R4).

use super::effective::WALL_CLOCK_MS;
use super::runtime;
use crate::extensions::bundle::manifest::BackendDecl;
use crate::extensions::bundle::{BundleRejection, Manifest, VerifiedBundle};

/// The interface versions this host runs. A well-formed version outside the list is refused with
/// the version named; a later release of the host adds its own.
pub const SUPPORTED_WORLDS: &[&str] = &["haex:backend@0.1.0"];

pub fn check(decl: &BackendDecl, component: &[u8]) -> Result<(), BundleRejection> {
    if !SUPPORTED_WORLDS.contains(&decl.world.as_str()) {
        return Err(BundleRejection::backend_world_unsupported(&decl.world));
    }
    let wall_clock = decl.resources.wall_clock_ms;
    if wall_clock.is_some_and(|ms| !WALL_CLOCK_MS.contains(&ms)) {
        return Err(BundleRejection::backend_resources_out_of_range(
            "wallClockMs",
        ));
    }
    runtime::validate(component)
        .map_err(|_| BundleRejection::backend_component_invalid(&decl.component))
}

/// [`check`] for a verified bundle; a manifest without a backend passes without a look.
pub fn check_bundle(bundle: &VerifiedBundle, manifest: &Manifest) -> Result<(), BundleRejection> {
    let Some(decl) = &manifest.backend else {
        return Ok(());
    };
    let component = bundle
        .file(&decl.component)
        .ok_or_else(|| BundleRejection::backend_component_invalid(&decl.component))?;
    check(decl, &component.data)
}

#[cfg(test)]
#[path = "install_check_tests.rs"]
mod tests;
