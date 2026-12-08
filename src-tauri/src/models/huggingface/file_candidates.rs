//! Pure normalization of file candidates: quantization labels, the tokenizer repository, and deduplicating and sorting results.

use super::HuggingFaceModelResult;
use std::collections::HashSet;

// ---------------------------------------------------------------------
// Pure normalization: quantization, tokenizer, dedup/sort
// ---------------------------------------------------------------------

/// Known GGUF quantization tokens, used to recover a quantization label
/// from a filename when the Hub does not expose one structurally. Order
/// does not matter for correctness — [`normalize_quantization_from_filename`]
/// always keeps the longest boundary-matched token.
pub(super) const KNOWN_QUANTIZATIONS: &[&str] = &[
    "IQ1_S", "IQ1_M", "IQ2_XXS", "IQ2_XS", "IQ2_S", "IQ2_M", "IQ3_XXS", "IQ3_XS", "IQ3_S", "IQ3_M",
    "IQ4_NL", "IQ4_XS", "Q2_K", "Q3_K_S", "Q3_K_M", "Q3_K_L", "Q3_K", "Q4_0", "Q4_1", "Q4_K_S",
    "Q4_K_M", "Q4_K", "Q5_0", "Q5_1", "Q5_K_S", "Q5_K_M", "Q5_K", "Q6_K", "Q8_0", "BF16", "F16",
    "F32",
];

/// Extracts a normalized quantization label from a GGUF filename by
/// matching known tokens on a word boundary (surrounded by start/end of
/// string or a non-alphanumeric character), preferring the longest match
/// so e.g. `Q3_K_M` wins over the `Q3_K` it also contains.
pub fn normalize_quantization_from_filename(filename: &str) -> Option<String> {
    let upper = filename.to_ascii_uppercase();
    let bytes = upper.as_bytes();
    let mut best: Option<&str> = None;
    for token in KNOWN_QUANTIZATIONS {
        if best.is_some_and(|b| token.len() <= b.len()) {
            continue;
        }
        // Every occurrence is checked, not just the first: a leading
        // non-boundary hit (`XQ4_0Y-Q4_0.gguf`) must not hide the real one.
        let matched = upper.match_indices(token).any(|(idx, _)| {
            let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
            let after_idx = idx + token.len();
            let after_ok = after_idx >= bytes.len() || !bytes[after_idx].is_ascii_alphanumeric();
            before_ok && after_ok
        });
        if matched {
            best = Some(token);
        }
    }
    best.map(|s| s.to_string())
}

/// Resolves the tokenizer for a repository from its own sibling file list
/// (research.md Entscheidung 4: no guessed default). Only a `tokenizer.json`
/// inside the *same* repository counts as "sicher ermittelt" — a
/// `base_model` card hint is not proof the quantized repo re-published a
/// matching tokenizer, so it is intentionally not used as a source here.
pub fn resolve_tokenizer_repo(
    repo_id: &str,
    sibling_filenames: &[String],
) -> (Option<String>, bool) {
    if sibling_filenames.iter().any(|f| f == "tokenizer.json") {
        (Some(repo_id.to_string()), false)
    } else {
        (None, true)
    }
}

/// Deduplicates by `repoId` (first occurrence wins) and sorts
/// deterministically: descending downloads, then ascending `repoId` as a
/// stable tie-breaker independent of Hub response ordering.
pub fn dedupe_and_sort(results: &mut Vec<HuggingFaceModelResult>) {
    let mut seen: HashSet<String> = HashSet::new();
    results.retain(|r| seen.insert(r.repo_id.clone()));
    results.sort_by(|a, b| {
        b.downloads
            .unwrap_or(0)
            .cmp(&a.downloads.unwrap_or(0))
            .then_with(|| a.repo_id.cmp(&b.repo_id))
    });
}

pub(super) fn catalog_match_for(repo_id: &str, filename: &str) -> (bool, Option<String>) {
    for entry in crate::catalog::entries() {
        if entry.hf_repo == repo_id && entry.hf_filename == filename {
            return (true, Some(entry.id.clone()));
        }
    }
    (false, None)
}
