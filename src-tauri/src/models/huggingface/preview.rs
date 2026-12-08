//! Resolving a revision to a commit, previewing an install with the real file size, and checking an installed model for updates.

use super::{
    catalog_match_for, derive_model_id, is_commit_sha, normalize_quantization_from_filename,
    resolve_tokenizer_repo, validate_gguf_filename, validate_repo_id, validate_revision_ref,
    HfClient, InstallPreview, MetadataProvenance, MetadataProvenanceSource, RevisionResolution,
    DEFAULT_REVISION_REF,
};
use crate::error::{HaexError, Result};
use crate::hardware::{classify, Fit, HardwareInfo, ModelFitInputs};

/// Resolves an optional user-supplied revision (branch, tag, or SHA) to a
/// concrete commit SHA (research.md Entscheidung 7). `revision_ref` is set
/// to the tracked branch/tag name for anything other than a direct SHA
/// pin — including the implicit `main` default — so
/// `check_huggingface_model_updates` has something to compare later.
pub async fn resolve_revision(
    hf: &HfClient,
    repo_id: &str,
    revision: Option<&str>,
) -> Result<RevisionResolution> {
    validate_repo_id(repo_id)?;
    if let Some(r) = revision {
        validate_revision_ref(r)?;
        if is_commit_sha(r) {
            let info = hf.repo_info(repo_id, Some(r)).await?;
            let sha = info.sha.unwrap_or_else(|| r.to_string());
            return Ok(RevisionResolution {
                sha,
                revision_ref: None,
            });
        }
        let info = hf.repo_info(repo_id, Some(r)).await?;
        let sha = info.sha.ok_or_else(|| HaexError::InvalidInput {
            reason: format!("could not resolve revision '{r}' for {repo_id}"),
        })?;
        return Ok(RevisionResolution {
            sha,
            revision_ref: Some(r.to_string()),
        });
    }
    let info = hf.repo_info(repo_id, None).await?;
    let sha = info.sha.ok_or_else(|| HaexError::InvalidInput {
        reason: format!("could not resolve the default revision for {repo_id}"),
    })?;
    Ok(RevisionResolution {
        sha,
        revision_ref: Some(DEFAULT_REVISION_REF.to_string()),
    })
}

/// `preview_huggingface_install`: resolves the revision, looks up the
/// file's real size (best-effort) and tokenizer, and classifies hardware
/// fit — without downloading or persisting anything.
#[allow(clippy::too_many_arguments)]
pub async fn preview_install(
    hf: &HfClient,
    hw: &HardwareInfo,
    repo_id: &str,
    filename: &str,
    revision: Option<&str>,
    tokenizer_repo_override: Option<&str>,
    context_window_override: Option<u64>,
) -> Result<InstallPreview> {
    validate_repo_id(repo_id)?;
    validate_gguf_filename(filename)?;
    if let Some(tokenizer_repo) = tokenizer_repo_override {
        validate_repo_id(tokenizer_repo)?;
    }
    let resolved = resolve_revision(hf, repo_id, revision).await?;
    let info = hf.repo_info(repo_id, Some(&resolved.sha)).await?;
    let sibling_names: Vec<String> = info
        .siblings
        .as_ref()
        .map(|s| s.iter().map(|s| s.rfilename.clone()).collect())
        .unwrap_or_default();
    if !sibling_names.iter().any(|s| s == filename) {
        return Err(HaexError::InvalidInput {
            reason: format!("{filename} not found in {repo_id}@{}", resolved.sha),
        });
    }
    let size_bytes = hf
        .tree(repo_id, &resolved.sha)
        .await
        .unwrap_or_default()
        .into_iter()
        .find(|e| e.path == filename)
        .and_then(|e| e.lfs.and_then(|l| l.size).or(e.size));
    let (auto_tokenizer_repo, _) = resolve_tokenizer_repo(repo_id, &sibling_names);
    let tokenizer_repo = tokenizer_repo_override
        .map(|s| s.to_string())
        .or(auto_tokenizer_repo);
    let tokenizer_required = tokenizer_repo.is_none();
    let quantization = normalize_quantization_from_filename(filename);
    let context_window = context_window_override;
    let fit = size_bytes
        .map(|sz| {
            classify(
                hw,
                ModelFitInputs {
                    file_size_bytes: sz,
                    context_window,
                },
            )
        })
        .unwrap_or(Fit::Unknown);
    let (catalog_match, catalog_entry_id) = catalog_match_for(repo_id, filename);
    Ok(InstallPreview {
        model_id: derive_model_id(repo_id, filename),
        name: filename.to_string(),
        repo_id: repo_id.to_string(),
        filename: filename.to_string(),
        revision: resolved.sha,
        revision_ref: resolved.revision_ref,
        size_bytes,
        metadata_provenance: MetadataProvenance {
            quantization: if quantization.is_some() {
                MetadataProvenanceSource::FilenameHeuristic
            } else {
                MetadataProvenanceSource::Unknown
            },
            // This value is supplied by the caller, not read from Hub
            // metadata; it therefore has no stronger provenance than unknown.
            context_window: MetadataProvenanceSource::Unknown,
        },
        quantization,
        context_window,
        tokenizer_repo,
        tokenizer_required,
        catalog_match,
        catalog_entry_id,
        fit,
        requires_explicit_too_big_confirmation: matches!(fit, Fit::TooBig),
    })
}

/// Looks up a single file's real byte size from the repo's file tree at a
/// resolved commit SHA. Used as a pre-flight, bandwidth-cheap check before
/// a download that must enforce the `TooBig` confirmation gate — reusing
/// [`HfClient::tree`] instead of duplicating the tree call/parse.
pub async fn lookup_file_size(
    hf: &HfClient,
    repo_id: &str,
    revision_sha: &str,
    filename: &str,
) -> Result<Option<u64>> {
    validate_repo_id(repo_id)?;
    let entries = hf.tree(repo_id, revision_sha).await?;
    Ok(entries
        .into_iter()
        .find(|e| e.path == filename)
        .and_then(|e| e.lfs.and_then(|l| l.size).or(e.size)))
}

/// `check_huggingface_model_updates`: resolves the tracked `revision_ref`
/// to its current commit SHA. Never touches local state — the caller
/// compares against the stored `installedRevision`.
pub async fn check_update(hf: &HfClient, repo_id: &str, revision_ref: &str) -> Result<String> {
    validate_repo_id(repo_id)?;
    validate_revision_ref(revision_ref)?;
    let info = hf.repo_info(repo_id, Some(revision_ref)).await?;
    info.sha.ok_or_else(|| HaexError::InvalidInput {
        reason: format!("could not resolve '{revision_ref}' for {repo_id}"),
    })
}
