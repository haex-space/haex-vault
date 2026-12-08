//! Searching the Hub's model list: query validation, paging by cursor and normalizing the hits.

use super::{
    catalog_match_for, dedupe_and_sort, extract_license, is_gated, is_gguf_filename,
    normalize_quantization_from_filename, resolve_tokenizer_repo, validate_repo_id, HfClient,
    HuggingFaceFileCandidate, HuggingFaceModelResult, MetadataProvenance, MetadataProvenanceSource,
    RawModelInfo, DEFAULT_LIMIT,
};
use crate::error::{HaexError, Result};
use crate::hardware::Fit;
use reqwest::Url;
use serde::Serialize;

// ---------------------------------------------------------------------
// Orchestration (used directly by models::commands)
// ---------------------------------------------------------------------

pub(super) fn validate_search_query(query: Option<&str>) -> Result<Option<String>> {
    let Some(query) = query else {
        return Ok(None);
    };
    let trimmed = query.trim();
    if trimmed.chars().count() < 2 {
        return Err(HaexError::InvalidInput {
            reason: "search query must be at least 2 characters".into(),
        });
    }
    if trimmed.len() > 200 {
        return Err(HaexError::InvalidInput {
            reason: "search query is too long".into(),
        });
    }
    Ok(Some(trimmed.to_string()))
}

/// The `cursor` of the `rel="next"` entry of the Hub's `Link` header, the way the Hub paginates
/// its model list (`<https://…/api/models?…&cursor=…>; rel="next"`).
pub(super) fn next_cursor_from_link_header(link: Option<&str>) -> Option<String> {
    link?
        .split(',')
        .filter(|entry| entry.contains("rel=\"next\""))
        .find_map(|entry| {
            let target = entry.split(';').next()?.trim().strip_prefix('<')?;
            let url = Url::parse(target.strip_suffix('>')?).ok()?;
            url.query_pairs()
                .find(|(key, _)| key == "cursor")
                .map(|(_, value)| value.into_owned())
        })
}

pub(super) fn normalize_search_hit(hit: RawModelInfo) -> Option<HuggingFaceModelResult> {
    if hit.private.unwrap_or(false) || is_gated(&hit.gated) {
        return None;
    }
    if validate_repo_id(&hit.id).is_err() {
        return None;
    }
    let sha = hit.sha.clone()?;
    let sibling_names: Vec<String> = hit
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
        return None;
    }
    let (tokenizer_repo, tokenizer_required) = resolve_tokenizer_repo(&hit.id, &sibling_names);
    let license = extract_license(&hit);
    let files = gguf_names
        .into_iter()
        .map(|filename| {
            let quantization = normalize_quantization_from_filename(&filename);
            let (catalog_match, catalog_entry_id) = catalog_match_for(&hit.id, &filename);
            HuggingFaceFileCandidate {
                repo_id: hit.id.clone(),
                filename,
                revision: sha.clone(),
                revision_ref: None,
                size_bytes: None,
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
                fit: Fit::Unknown,
                catalog_match,
                catalog_entry_id,
            }
        })
        .collect();
    Some(HuggingFaceModelResult {
        repo_id: hit.id.clone(),
        display_name: hit.id.clone(),
        author: hit.author,
        license,
        downloads: hit.downloads,
        files,
        source_revision: Some(sha),
        revision_ref: None,
    })
}

pub const DEFAULT_TOP_LIMIT: usize = 10;

/// One page of search hits and the cursor of the next page, if there is one.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HuggingFaceSearchPage {
    pub results: Vec<HuggingFaceModelResult>,
    pub next_cursor: Option<String>,
}

/// `search_huggingface_models`: validates an optional query, fetches one page
/// from the Hub, normalizes every hit, then deduplicates and deterministically
/// sorts the page. Without a query the Hub's download sort supplies the default
/// top-model view of chat models, ten per page; explicit searches page by twenty.
/// `cursor` continues a list with the `next_cursor` of the previous page.
pub async fn search_models(
    hf: &HfClient,
    query: Option<&str>,
    limit: Option<usize>,
    cursor: Option<&str>,
) -> Result<HuggingFaceSearchPage> {
    let query = validate_search_query(query)?;
    // The cap doubles as the default, so an explicit search gets twenty
    // results and the query-less discovery view ten.
    let max_limit = if query.is_some() {
        DEFAULT_LIMIT
    } else {
        DEFAULT_TOP_LIMIT
    };
    let capped = limit.unwrap_or(max_limit).clamp(1, max_limit);
    let (hits, next_cursor) = hf.search(query.as_deref(), capped, cursor).await?;
    let mut results: Vec<HuggingFaceModelResult> =
        hits.into_iter().filter_map(normalize_search_hit).collect();
    dedupe_and_sort(&mut results);
    results.truncate(capped);
    Ok(HuggingFaceSearchPage {
        results,
        next_cursor,
    })
}
