//! Fetching the details of one repository: resolved revision, files, license and the fit for this device.

use super::{
    catalog_match_for, extract_license, is_commit_sha, is_gated, is_gguf_filename,
    normalize_quantization_from_filename, resolve_tokenizer_repo, validate_repo_id,
    validate_revision_ref, HfClient, HuggingFaceFileCandidate, HuggingFaceModelResult,
    MetadataProvenance, MetadataProvenanceSource,
};
use crate::error::{HaexError, Result};
use crate::hardware::{classify, Fit, HardwareInfo, ModelFitInputs};
use std::collections::HashMap;

/// `get_huggingface_model_details`: fetches repo metadata (resolving
/// `revision` to a commit SHA in the same call) plus the file tree for
/// real byte sizes, then normalizes every GGUF file candidate.
///
/// The tree call is best-effort: a failure there degrades every file's
/// `sizeBytes`/`fit` to `None`/`Unknown` rather than failing the whole
/// details call — file listing and installability do not depend on it.
pub async fn get_model_details(
    hf: &HfClient,
    hw: &HardwareInfo,
    repo_id: &str,
    revision: Option<&str>,
) -> Result<HuggingFaceModelResult> {
    validate_repo_id(repo_id)?;
    if let Some(r) = revision {
        validate_revision_ref(r)?;
    }
    let info = hf.repo_info(repo_id, revision).await?;
    if info.private.unwrap_or(false) || is_gated(&info.gated) {
        return Err(HaexError::InvalidInput {
            reason: format!("{repo_id} is private or gated"),
        });
    }
    let sha = info.sha.clone().ok_or_else(|| HaexError::InvalidInput {
        reason: format!("could not resolve a revision for {repo_id}"),
    })?;
    let sibling_names: Vec<String> = info
        .siblings
        .as_ref()
        .map(|s| s.iter().map(|s| s.rfilename.clone()).collect())
        .unwrap_or_default();
    let gguf_names: Vec<String> = sibling_names
        .iter()
        .filter(|f| is_gguf_filename(f))
        .cloned()
        .collect();
    if gguf_names.is_empty() {
        return Err(HaexError::UnsupportedFormat {
            filename: repo_id.to_string(),
        });
    }
    let sizes: HashMap<String, u64> = hf
        .tree(repo_id, &sha)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            let size = e.lfs.and_then(|l| l.size).or(e.size)?;
            Some((e.path, size))
        })
        .collect();
    let (tokenizer_repo, tokenizer_required) = resolve_tokenizer_repo(repo_id, &sibling_names);
    let license = extract_license(&info);
    let revision_ref = revision
        .map(|r| r.to_string())
        .filter(|r| !is_commit_sha(r));
    let files = gguf_names
        .into_iter()
        .map(|filename| {
            let size_bytes = sizes.get(&filename).copied();
            let quantization = normalize_quantization_from_filename(&filename);
            let fit = size_bytes
                .map(|sz| {
                    classify(
                        hw,
                        ModelFitInputs {
                            file_size_bytes: sz,
                            context_window: None,
                        },
                    )
                })
                .unwrap_or(Fit::Unknown);
            let (catalog_match, catalog_entry_id) = catalog_match_for(repo_id, &filename);
            HuggingFaceFileCandidate {
                repo_id: repo_id.to_string(),
                filename,
                revision: sha.clone(),
                revision_ref: revision_ref.clone(),
                size_bytes,
                metadata_provenance: MetadataProvenance {
                    quantization: if quantization.is_some() {
                        MetadataProvenanceSource::FilenameHeuristic
                    } else {
                        MetadataProvenanceSource::Unknown
                    },
                    context_window: MetadataProvenanceSource::Unknown,
                },
                quantization,
                context_window: None,
                tokenizer_repo: tokenizer_repo.clone(),
                tokenizer_required,
                fit,
                catalog_match,
                catalog_entry_id,
            }
        })
        .collect();
    Ok(HuggingFaceModelResult {
        repo_id: repo_id.to_string(),
        display_name: repo_id.to_string(),
        author: info.author,
        license,
        downloads: info.downloads,
        files,
        source_revision: Some(sha),
        revision_ref,
    })
}
