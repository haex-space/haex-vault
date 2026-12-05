//! Where the component of a backend comes from: the stored, hash-checked file of the bundle the
//! frame runs (spec 110, FR-004, SC-007).
//!
//! The file is read by its expected hash and hashed again on every load, so a stored blob that
//! was changed after install is not run. The compiled component stays in the runtime's cache
//! under the hash of its bytes, so a second call does not compile again.

use std::sync::Arc;

use super::error::InvocationError;
use super::limits::RunBounds;
use super::runtime::Prepared;
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::bundle::manifest::Manifest;
use crate::extensions::bundle::store::{read_verified_file_within, VerifiedFile};
use crate::storage::query::Query;

enum Found {
    NoBackend,
    Unverified,
    Component(Vec<u8>),
}

/// The compiled backend of the extension the frame belongs to.
pub fn load(ctx: &CallContext, bounds: &RunBounds) -> Result<Arc<Prepared>, InvocationError> {
    let bundle_id = ctx
        .session
        .source
        .bundle()
        .ok_or(InvocationError::NoBackend)?;
    let max_component = bounds.max_component;
    let found = ctx
        .db
        .read_blocking(move |q| {
            let Some(manifest) = q.query_row(
                "SELECT manifest_json FROM extension_bundles WHERE id = ?1",
                &[&bundle_id.to_string()],
                |r| r.get::<_, Vec<u8>>(0),
            )?
            else {
                return Ok(Found::NoBackend);
            };
            let Some(declared) = Manifest::from_stored(&manifest)
                .ok()
                .and_then(|manifest| manifest.backend)
            else {
                return Ok(Found::NoBackend);
            };
            Ok(
                match read_verified_file_within(q, bundle_id, &declared.component, max_component) {
                    Ok(VerifiedFile::Data(bytes)) => Found::Component(bytes),
                    // A missing file, a file over the bound, a blob that has not arrived and a
                    // blob that no longer matches its hash are all the same to the caller.
                    Ok(VerifiedFile::Missing | VerifiedFile::TooLarge) | Err(_) => {
                        Found::Unverified
                    }
                },
            )
        })
        .map_err(|_| InvocationError::BackendFailure("the backend cannot be read".to_owned()))?;
    match found {
        Found::NoBackend => Err(InvocationError::NoBackend),
        Found::Unverified => Err(InvocationError::Unverified),
        Found::Component(bytes) => ctx
            .host
            .backends()
            .prepare_for(ctx.session.extension_id, &bytes)
            .map_err(|_| {
                InvocationError::BackendFailure("the backend cannot be loaded".to_owned())
            }),
    }
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
