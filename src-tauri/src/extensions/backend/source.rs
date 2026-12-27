//! Where the component of a backend comes from: the stored, hash-checked file of the bundle the
//! frame runs (spec 110, FR-004, SC-007). A development frame has no bundle; its component comes
//! from the project folder (`dev_source`).
//!
//! The file is read by its expected hash and hashed when it is compiled, so a stored blob that
//! was changed after install is not run. The compiled component stays in the runtime's cache
//! under the hash of its bytes, so a second call neither compiles nor reads and hashes it again:
//! what runs is the code made from the bytes that were verified. A change of the stored blob is
//! seen the next time the component is compiled (a process start, an update, a disable).

use std::sync::Arc;

use super::dev_source;
use super::error::InvocationError;
use super::install_check::SUPPORTED_WORLDS;
use super::limits::RunBounds;
use super::runtime::Prepared;
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::bundle::manifest::Manifest;
use crate::extensions::bundle::store::{read_verified_file_within, VerifiedFile};
use crate::extensions::ids::extension_id as derive_extension_id;
use crate::extensions::registry::effective::effective_bundle;
use crate::storage::query::Query;
use sha2::{Digest, Sha256};

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            let pair = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(pair, 16).ok()
        })
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Reads only the signed manifest metadata, without loading every asset of a bundle for each
/// backend call. The actual component BLOB is hash-checked separately below, when it is compiled.
pub(crate) fn signed_manifest(
    q: &mut impl Query,
    bundle_id: uuid::Uuid,
) -> crate::error::Result<Option<(Vec<haex_bundle::sign::SignedFile>, Manifest)>> {
    let Some((manifest_bytes, signature_bytes)) = q.query_row(
        "SELECT manifest_json, signature_json FROM extension_bundles WHERE id = ?1",
        &[&bundle_id.to_string()],
        |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?)),
    )?
    else {
        return Ok(None);
    };
    let Ok(haex_bundle::jcs::JsonValue::Object(signature)) =
        haex_bundle::jcs::parse_canonical(&signature_bytes)
    else {
        return Ok(None);
    };
    if signature.len() != 4
        || !["files", "format", "publicKey", "signature"]
            .iter()
            .all(|key| signature.contains_key(*key))
        || signature
            .get("format")
            .and_then(haex_bundle::jcs::JsonValue::as_str)
            != Some(haex_bundle::format::BUNDLE_FORMAT)
    {
        return Ok(None);
    }
    let Some(public_key) = signature
        .get("publicKey")
        .and_then(haex_bundle::jcs::JsonValue::as_str)
    else {
        return Ok(None);
    };
    let Some(signature_hex) = signature
        .get("signature")
        .and_then(haex_bundle::jcs::JsonValue::as_str)
    else {
        return Ok(None);
    };
    let is_lower_hex = |text: &str| {
        text.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if public_key.len() != 64
        || !is_lower_hex(public_key)
        || signature_hex.len() != 128
        || !is_lower_hex(signature_hex)
    {
        return Ok(None);
    }
    let Some(haex_bundle::jcs::JsonValue::Array(raw_files)) = signature.get("files") else {
        return Ok(None);
    };
    let mut files = Vec::with_capacity(raw_files.len());
    for raw in raw_files {
        let Some(file) = raw.as_object() else {
            return Ok(None);
        };
        if file.len() != 3
            || !["path", "sha256", "size"]
                .iter()
                .all(|key| file.contains_key(*key))
        {
            return Ok(None);
        }
        let (Some(path), Some(hash), Some(size)) = (
            file.get("path")
                .and_then(haex_bundle::jcs::JsonValue::as_str),
            file.get("sha256")
                .and_then(haex_bundle::jcs::JsonValue::as_str),
            file.get("size")
                .and_then(haex_bundle::jcs::JsonValue::as_int),
        ) else {
            return Ok(None);
        };
        let Some(size) = u64::try_from(size).ok() else {
            return Ok(None);
        };
        if hash.len() != 64 || !is_lower_hex(hash) {
            return Ok(None);
        }
        files.push(haex_bundle::sign::SignedFile {
            path: path.to_owned(),
            sha256: hash.to_owned(),
            size,
        });
    }
    let Some(key_bytes) = hex_bytes(public_key) else {
        return Ok(None);
    };
    let Some(key) = haex_bundle::verify::strict_public_key(&key_bytes) else {
        return Ok(None);
    };
    let Some(signature_bytes) =
        hex_bytes(signature_hex).and_then(|bytes| <[u8; 64]>::try_from(bytes).ok())
    else {
        return Ok(None);
    };
    let message = haex_bundle::sign::signature_message(&files, public_key);
    if !haex_bundle::verify::verify_signature_strict(&key, &message, &signature_bytes) {
        return Ok(None);
    }
    let Some(signed_manifest) = files
        .iter()
        .find(|file| file.path == haex_bundle::format::MANIFEST_PATH)
    else {
        return Ok(None);
    };
    if signed_manifest.size != manifest_bytes.len() as u64
        || signed_manifest.sha256 != sha256_hex(&manifest_bytes)
    {
        return Ok(None);
    }
    let Ok(manifest) = Manifest::from_stored(&manifest_bytes) else {
        return Ok(None);
    };
    let Ok(manifest_json) = haex_bundle::jcs::parse_canonical(&manifest_bytes) else {
        return Ok(None);
    };
    let Some(manifest_object) = manifest_json.as_object() else {
        return Ok(None);
    };
    let backend_invalid = manifest_object.get("backend").is_some_and(|backend| {
        !matches!(backend, haex_bundle::jcs::JsonValue::Null)
            && haex_bundle::backend::check_backend(backend, &files).is_err()
    });
    if manifest.public_key.as_str() != public_key
        || bundle_id != crate::extensions::ids::bundle_id(&sha256_hex(&message))
        || backend_invalid
    {
        return Ok(None);
    }
    Ok(Some((files, manifest)))
}

enum Found {
    NoBackend,
    StaleFrame,
    UnsupportedWorld,
    Unverified,
    HasBackend,
    Component(Vec<u8>),
    /// Compiled in this process from bytes that were verified then; they are not read again.
    Cached(Arc<Prepared>),
}

/// Verify that the frame's current bundle offers a backend without reading its component bytes or
/// starting Wasmtime. This preserves the no-engine path for extensions without a backend.
pub fn check(ctx: &CallContext) -> Result<(), InvocationError> {
    let Some(bundle_id) = ctx.session.source.bundle() else {
        return dev_source::declared(ctx).map(drop);
    };
    let extension_id = ctx.session.extension_id;
    let found = ctx
        .db
        .read_blocking(move |q| {
            let current_bundle = effective_bundle(q, extension_id)?.map(|b| b.bundle_id);
            if current_bundle != Some(bundle_id) {
                return Ok(Found::StaleFrame);
            }
            let Some((_, manifest)) = signed_manifest(q, bundle_id)? else {
                return Ok(Found::Unverified);
            };
            if derive_extension_id(&manifest.public_key, &manifest.name) != extension_id {
                return Ok(Found::Unverified);
            }
            Ok(if manifest.backend.is_some() {
                Found::HasBackend
            } else {
                Found::NoBackend
            })
        })
        .map_err(|_| InvocationError::BackendFailure("the backend cannot be read".to_owned()))?;
    match found {
        Found::HasBackend => Ok(()),
        Found::NoBackend => Err(InvocationError::NoBackend),
        Found::StaleFrame => Err(InvocationError::Cancelled),
        Found::Unverified => Err(InvocationError::Unverified),
        Found::UnsupportedWorld => {
            unreachable!("the world is checked when the component is loaded")
        }
        Found::Component(_) | Found::Cached(_) => {
            unreachable!("component bytes were not loaded in this check")
        }
    }
}

/// The compiled backend of the extension the frame belongs to.
pub fn load(ctx: &CallContext, bounds: &RunBounds) -> Result<Arc<Prepared>, InvocationError> {
    let Some(bundle_id) = ctx.session.source.bundle() else {
        return dev_source::load(ctx, bounds);
    };
    let frame_extension_id = ctx.session.extension_id;
    let max_component = bounds.max_component;
    let host = ctx.host.clone();
    let found = ctx
        .db
        .read_blocking(move |q| {
            // Under the gate, a disable that finished while the call waited is seen here: it does
            // not change the effective bundle, so the bundle check alone would let the call run.
            let enabled = q.query_row(
                "SELECT enabled FROM extensions WHERE id = ?1 AND state = 'installed'",
                &[&frame_extension_id.to_string()],
                |r| r.get::<_, i64>(0),
            )?;
            if enabled != Some(1) {
                return Ok(Found::StaleFrame);
            }
            let current_bundle = effective_bundle(q, frame_extension_id)?.map(|b| b.bundle_id);
            if current_bundle != Some(bundle_id) {
                return Ok(Found::StaleFrame);
            }
            let Some((signed_files, manifest)) = signed_manifest(q, bundle_id)? else {
                return Ok(Found::Unverified);
            };
            if derive_extension_id(&manifest.public_key, &manifest.name) != frame_extension_id {
                return Ok(Found::Unverified);
            }
            let Some(declared) = manifest.backend else {
                return Ok(Found::NoBackend);
            };
            // A bundle that arrived by sync was not through the install check of this host.
            if !SUPPORTED_WORLDS.contains(&declared.world.as_str()) {
                return Ok(Found::UnsupportedWorld);
            }
            let Some(signed_file) = signed_files
                .iter()
                .find(|file| file.path == declared.component)
            else {
                return Ok(Found::Unverified);
            };
            let listed_hash = q.query_row(
                "SELECT sha256 FROM extension_bundle_files WHERE bundle_id = ?1 AND path = ?2",
                &[&bundle_id.to_string(), &declared.component],
                |r| r.get::<_, String>(0),
            )?;
            if listed_hash.as_deref() != Some(signed_file.sha256.as_str()) {
                return Ok(Found::Unverified);
            }
            // Verified when it was compiled (FR-004: before every start, a start being the first
            // use in a process, not every call), so a repeat call does not read and hash it again.
            if let Some(prepared) = host
                .backends_if_started()
                .and_then(|runtime| runtime.cached_for(frame_extension_id, &signed_file.sha256))
            {
                return Ok(
                    if prepared.len as u64 == signed_file.size && prepared.len <= max_component {
                        Found::Cached(prepared)
                    } else {
                        Found::Unverified
                    },
                );
            }
            Ok(
                match read_verified_file_within(q, bundle_id, &declared.component, max_component) {
                    Ok(VerifiedFile::Data(bytes)) if bytes.len() as u64 == signed_file.size => {
                        Found::Component(bytes)
                    }
                    Ok(VerifiedFile::Data(_)) => Found::Unverified,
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
        Found::StaleFrame => Err(InvocationError::Cancelled),
        Found::UnsupportedWorld => Err(InvocationError::BackendFailure(
            "the backend cannot be loaded".to_owned(),
        )),
        Found::Unverified => Err(InvocationError::Unverified),
        Found::HasBackend => unreachable!("component bytes were not loaded in this check"),
        Found::Cached(prepared) => Ok(prepared),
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
