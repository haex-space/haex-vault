//! Checks everything that crosses the trust boundary (repository ids, revisions, GGUF file names, download URLs) and derives the stable local model id.

use super::super::hash::sha256_bytes_hex;
use super::super::paths;
use super::{build_path_url, ALLOWED_DOWNLOAD_HOST};
use crate::error::{HaexError, Result};
use reqwest::Url;

// ---------------------------------------------------------------------
// Validation (spec 005 Phase 2 — path/host/input trust boundary)
// ---------------------------------------------------------------------

pub(super) const MAX_REPO_SEGMENT_LEN: usize = 96;

/// Validates a public Hugging Face model repository id: exactly one
/// `owner/name` separator, each segment a bounded, printable,
/// non-traversal token.
pub fn validate_repo_id(repo_id: &str) -> Result<()> {
    let bad = || HaexError::InvalidInput {
        reason: format!("invalid Hugging Face repository id: {repo_id:?}"),
    };
    if repo_id.is_empty() || repo_id.len() > 2 * MAX_REPO_SEGMENT_LEN + 1 {
        return Err(bad());
    }
    if repo_id.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(bad());
    }
    let mut parts = repo_id.split('/');
    let owner = parts.next().ok_or_else(bad)?;
    let name = parts.next().ok_or_else(bad)?;
    if parts.next().is_some() {
        return Err(bad());
    }
    for segment in [owner, name] {
        if !crate::files::local::edit::is_path_part(segment) || segment.len() > MAX_REPO_SEGMENT_LEN
        {
            return Err(bad());
        }
        if !segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        {
            return Err(bad());
        }
    }
    Ok(())
}

/// Validates a user-supplied revision pointer (branch, tag, or full commit
/// SHA) before it is used in any HTTP path segment. Deliberately stricter
/// than a real branch name may allow (no `/`) — Hugging Face model
/// revisions in practice do not need one, and rejecting it keeps every
/// revision a single, unambiguous URL path segment.
pub fn validate_revision_ref(revision: &str) -> Result<()> {
    let bad = || HaexError::InvalidInput {
        reason: format!("invalid revision: {revision:?}"),
    };
    if revision.is_empty() || revision.len() > 200 {
        return Err(bad());
    }
    if revision
        .chars()
        .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(bad());
    }
    // Stricter than a path part: a git revision holds no two dots at all.
    // ast-grep-ignore: own-dot-dot-check
    if revision.contains("..") || revision.contains('/') || revision.contains('\\') {
        return Err(bad());
    }
    Ok(())
}

/// `true` when `s` is a fully resolved git commit SHA: 40 lowercase hex
/// characters.
pub fn is_commit_sha(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// `true` when `filename` names an installable GGUF file.
pub fn is_gguf_filename(filename: &str) -> bool {
    filename.to_ascii_lowercase().ends_with(".gguf")
}

/// Validates a GGUF filename against the same charset/traversal rules as
/// every other locally-stored model file (`models::paths`) plus the
/// `.gguf` extension requirement. Reuses `paths`'s validator directly —
/// spec 005 plan §"Graphify-Konsultation" is explicit that there must be
/// no second path validator.
pub fn validate_gguf_filename(filename: &str) -> Result<()> {
    paths::validate_filename(filename)?;
    if !is_gguf_filename(filename) {
        return Err(HaexError::UnsupportedFormat {
            filename: filename.to_string(),
        });
    }
    Ok(())
}

/// Validates that `url_str` is an `https` URL targeting the real
/// Hugging Face host. Applied only to the final constructed download URL
/// ([`resolve_download_url`]) — the configurable `HfClient::base_url` used
/// for search/details/tree/revision calls is a deliberate test seam and is
/// not subject to this allowlist.
pub(super) fn validate_public_https_url(url_str: &str) -> Result<()> {
    let bad = |reason: String| HaexError::InvalidInput { reason };
    let parsed = Url::parse(url_str).map_err(|e| bad(format!("invalid URL: {e}")))?;
    if parsed.scheme() != "https" {
        return Err(bad(format!("URL must use https: {url_str}")));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| bad(format!("URL has no host: {url_str}")))?;
    if host != ALLOWED_DOWNLOAD_HOST {
        return Err(bad(format!("URL host not allowed: {host}")));
    }
    Ok(())
}

/// Builds and validates the final `resolve/<sha>/<filename>` download URL.
/// Requires an already-resolved commit SHA — a mutable ref must go through
/// [`resolve_revision`](super::resolve_revision) first.
pub fn resolve_download_url(
    base_url: &str,
    repo_id: &str,
    revision: &str,
    filename: &str,
) -> Result<String> {
    validate_repo_id(repo_id)?;
    if !is_commit_sha(revision) {
        return Err(HaexError::InvalidInput {
            reason: "download requires an already-resolved commit SHA".into(),
        });
    }
    validate_gguf_filename(filename)?;
    let url = build_path_url(
        base_url,
        &["".to_string()],
        repo_id,
        &["resolve", revision, filename],
    )?;
    validate_public_https_url(url.as_str())?;
    Ok(url.to_string())
}

// ---------------------------------------------------------------------
// Deterministic model id (data-model.md §"Persistenzänderung: models")
// ---------------------------------------------------------------------

pub(super) const MODEL_ID_ENCODING_PREFIX: &str = "haex-hf-model-id-v1";

/// Derives the stable local model id for a `(repoId, filename)` pair:
/// `hf-` + lowercase-hex SHA-256 of a versioned, length-prefixed encoding.
/// Two different `(repoId, filename)` pairs cannot collide because each
/// component is length-prefixed before concatenation.
pub fn derive_model_id(repo_id: &str, filename: &str) -> String {
    let mut buf =
        Vec::with_capacity(MODEL_ID_ENCODING_PREFIX.len() + 8 + repo_id.len() + filename.len());
    buf.extend_from_slice(MODEL_ID_ENCODING_PREFIX.as_bytes());
    for part in [repo_id, filename] {
        let bytes = part.as_bytes();
        buf.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        buf.extend_from_slice(bytes);
    }
    format!("hf-{}", sha256_bytes_hex(&buf))
}
