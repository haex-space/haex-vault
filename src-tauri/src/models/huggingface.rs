//! Free Hugging Face model discovery and installation boundary (spec 005).
//!
//! Owns every anonymous HTTP call to the public Hugging Face Hub API,
//! repository/filename/revision validation, GGUF filtering, and the pure
//! normalization (quantization, tokenizer, provenance) that turns a raw
//! Hub response into the contract types in
//! `specs/005-huggingface-model-discovery/contracts/tauri-commands.md`.
//! `commands.rs` calls into this module; it never talks to `reqwest`
//! directly for Hugging Face traffic.
//!
//! [`HfClient::base_url`] is overridable so tests point it at a local
//! `wiremock` server instead of the real Hub — search, details, revision
//! resolution and GGUF-header parsing are all exercised without a real
//! network call.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::hardware::Fit;

mod client;
mod details;
mod file_candidates;
mod gguf_header;
mod preview;
mod search;
mod validation;
mod wire;

pub use client::HfClient;
pub use details::get_model_details;
use file_candidates::catalog_match_for;
pub use file_candidates::{
    dedupe_and_sort, normalize_quantization_from_filename, resolve_tokenizer_repo,
};
pub use gguf_header::parse_gguf_context_length;
pub use preview::{check_update, lookup_file_size, preview_install, resolve_revision};
use search::next_cursor_from_link_header;
pub use search::{search_models, HuggingFaceSearchPage, DEFAULT_TOP_LIMIT};
pub use validation::{
    derive_model_id, is_commit_sha, is_gguf_filename, resolve_download_url, validate_gguf_filename,
    validate_repo_id, validate_revision_ref,
};
use wire::{
    build_path_url, extract_license, finish_response, is_gated, map_reqwest_err, RawModelInfo,
    RawTreeEntry,
};

/// Production Hugging Face Hub host. The only host [`resolve_download_url`]
/// accepts (Entscheidung: "HTTPS-Host ... Validierung").
pub const DEFAULT_BASE_URL: &str = "https://huggingface.co";

/// Research.md Entscheidung 10: "höchstens 20 normalisierte Repository-
/// Treffer pro Seite". A client-requested limit is clamped to this value.
pub const DEFAULT_LIMIT: usize = 20;

/// The branch haex-vault tracks when the caller does not pin an explicit
/// revision. Recorded as `revisionRef` so `check_huggingface_model_updates`
/// has something to compare against later.
const DEFAULT_REVISION_REF: &str = "main";

/// Wall-clock budget for a single Hub metadata request. Generous relative
/// to `download::download_to_file`'s streaming transfer, which has no
/// fixed timeout — this only bounds the small JSON/range calls here.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Only host allowed as the target of an actual file download
/// ([`resolve_download_url`]). Metadata calls go through the
/// caller-supplied, test-overridable `base_url` instead — see
/// [`HfClient::new`].
const ALLOWED_DOWNLOAD_HOST: &str = "huggingface.co";

// ---------------------------------------------------------------------
// Contract types (specs/005.../data-model.md, contracts/tauri-commands.md)
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetadataProvenanceSource {
    HubMetadata,
    FilenameHeuristic,
    GgufHeader,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataProvenance {
    pub quantization: MetadataProvenanceSource,
    pub context_window: MetadataProvenanceSource,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HuggingFaceFileCandidate {
    pub repo_id: String,
    pub filename: String,
    pub revision: String,
    pub revision_ref: Option<String>,
    pub size_bytes: Option<u64>,
    pub quantization: Option<String>,
    pub context_window: Option<u64>,
    pub tokenizer_repo: Option<String>,
    pub tokenizer_required: bool,
    pub fit: Fit,
    pub catalog_match: bool,
    pub catalog_entry_id: Option<String>,
    pub metadata_provenance: MetadataProvenance,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HuggingFaceModelResult {
    pub repo_id: String,
    pub display_name: String,
    pub author: Option<String>,
    pub license: Option<String>,
    pub downloads: Option<u64>,
    pub files: Vec<HuggingFaceFileCandidate>,
    pub source_revision: Option<String>,
    pub revision_ref: Option<String>,
}

/// Return shape of `preview_huggingface_install` (contracts/tauri-commands.md).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallPreview {
    pub model_id: String,
    pub name: String,
    pub repo_id: String,
    pub filename: String,
    pub revision: String,
    pub revision_ref: Option<String>,
    pub size_bytes: Option<u64>,
    pub quantization: Option<String>,
    pub context_window: Option<u64>,
    pub tokenizer_repo: Option<String>,
    pub tokenizer_required: bool,
    pub catalog_match: bool,
    pub catalog_entry_id: Option<String>,
    pub metadata_provenance: MetadataProvenance,
    pub fit: Fit,
    pub requires_explicit_too_big_confirmation: bool,
}

/// A resolved mutable-ref-to-commit-SHA outcome (research.md Entscheidung 7).
#[derive(Debug, Clone)]
pub struct RevisionResolution {
    pub sha: String,
    /// `None` for a direct SHA pin — there is nothing to track for updates.
    pub revision_ref: Option<String>,
}

#[cfg(test)]
#[path = "huggingface_tests.rs"]
mod tests;
