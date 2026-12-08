//! The raw shapes of the Hub's JSON answers and the helpers that turn responses, errors and URL parts into the crate's types.

use crate::error::{HaexError, Result};
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use serde_json::Value;

// ---------------------------------------------------------------------
// HTTP transport boundary
// ---------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(super) struct RawSibling {
    pub(super) rfilename: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct RawCardData {
    #[serde(default)]
    pub(super) license: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RawModelInfo {
    pub(super) id: String,
    #[serde(default)]
    pub(super) author: Option<String>,
    #[serde(default)]
    pub(super) downloads: Option<u64>,
    #[serde(default)]
    pub(super) gated: Value,
    #[serde(default)]
    pub(super) private: Option<bool>,
    #[serde(default)]
    pub(super) sha: Option<String>,
    #[serde(default)]
    pub(super) card_data: Option<RawCardData>,
    #[serde(default)]
    pub(super) siblings: Option<Vec<RawSibling>>,
    #[serde(default)]
    pub(super) tags: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, Default)]
pub(super) struct RawLfsInfo {
    #[serde(default)]
    pub(super) size: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub(super) struct RawTreeEntry {
    pub(super) path: String,
    #[serde(default)]
    pub(super) size: Option<u64>,
    #[serde(default)]
    pub(super) lfs: Option<RawLfsInfo>,
}

pub(super) fn is_gated(v: &Value) -> bool {
    !matches!(v, Value::Bool(false) | Value::Null)
}

pub(super) fn extract_license(info: &RawModelInfo) -> Option<String> {
    if let Some(license) = info.card_data.as_ref().and_then(|cd| cd.license.clone()) {
        if !license.is_empty() {
            return Some(license);
        }
    }
    info.tags
        .as_ref()?
        .iter()
        .find_map(|t| t.strip_prefix("license:").map(|s| s.to_string()))
}

pub(super) fn map_reqwest_err(e: reqwest::Error) -> HaexError {
    if e.is_timeout() {
        HaexError::Timeout {
            reason: e.to_string(),
        }
    } else {
        HaexError::Network {
            reason: e.to_string(),
        }
    }
}

pub(super) async fn finish_response(resp: reqwest::Response) -> Result<reqwest::Response> {
    let status = resp.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        return Err(HaexError::RateLimited {
            retry_after_seconds: retry_after,
        });
    }
    if !status.is_success() && status != StatusCode::PARTIAL_CONTENT {
        let body = resp.text().await.unwrap_or_default();
        let truncated: String = body.chars().take(500).collect();
        return Err(HaexError::HttpStatus {
            status: status.as_u16(),
            reason: truncated,
        });
    }
    Ok(resp)
}

/// Builds `<base>/<prefix...>/<owner>/<name>/<extra...>` with every
/// segment percent-encoded by `Url::path_segments_mut`. `repo_id` is split
/// on its single validated `/` so `owner` and `name` land as two distinct
/// path segments rather than one segment containing an encoded slash.
pub(super) fn build_path_url(
    base_url: &str,
    prefix: &[String],
    repo_id: &str,
    extra: &[&str],
) -> Result<Url> {
    let mut url = Url::parse(base_url).map_err(|e| HaexError::InvalidInput {
        reason: format!("invalid base url: {e}"),
    })?;
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| HaexError::InvalidInput {
                reason: "base url cannot be a base".into(),
            })?;
        for p in prefix {
            if !p.is_empty() {
                segments.push(p);
            }
        }
        for part in repo_id.split('/') {
            segments.push(part);
        }
        for e in extra {
            segments.push(e);
        }
    }
    Ok(url)
}
