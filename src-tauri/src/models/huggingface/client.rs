//! The test-overridable HTTP client for the public Hub: model list, repository info, file tree and range requests for file headers.

use super::{
    build_path_url, finish_response, map_reqwest_err, next_cursor_from_link_header, RawModelInfo,
    RawTreeEntry, REQUEST_TIMEOUT,
};
use crate::error::{HaexError, Result};
use futures::StreamExt;
use reqwest::{Client, StatusCode, Url};
use std::time::Duration;

/// Thin, test-overridable HTTP boundary around the public Hugging Face Hub
/// API. Every method validates its own inputs before building a URL.
pub struct HfClient {
    pub(super) client: Client,
    pub(super) base_url: String,
}

impl HfClient {
    /// `base_url` is `DEFAULT_BASE_URL` in production; tests pass a
    /// `wiremock` server URL.
    pub fn new(base_url: impl Into<String>) -> Result<Self> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .user_agent(concat!("haex/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| HaexError::Network {
                reason: format!("build reqwest client: {e}"),
            })?;
        Ok(Self {
            client,
            base_url: base_url.into(),
        })
    }

    /// HuggingFace, or the e2e suite's stand-in server (`stand_in.rs`).
    pub fn production() -> Result<Self> {
        Self::new(super::super::stand_in::hf_base_url())
    }

    /// One page of the Hub's model list. `cursor` is the opaque token the Hub handed out with the
    /// previous page; the returned one (if any) continues the same list.
    pub(super) async fn search(
        &self,
        query: Option<&str>,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<(Vec<RawModelInfo>, Option<String>)> {
        let mut url = Url::parse(&self.base_url).map_err(|e| HaexError::InvalidInput {
            reason: format!("invalid base url: {e}"),
        })?;
        {
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| HaexError::InvalidInput {
                    reason: "base url cannot be a base".into(),
                })?;
            segments.push("api").push("models");
        }
        {
            let mut query_pairs = url.query_pairs_mut();
            if let Some(query) = query {
                query_pairs.append_pair("search", query);
            }
            // Only GGUF repositories can be installed. Asking the Hub for them (instead of
            // dropping the rest afterwards) keeps pages full: the most downloaded models of all
            // are bert, gpt2 and the like, which would leave nothing of a page of ten.
            query_pairs.append_pair("filter", "gguf");
            if query.is_none() {
                // The query-less list is the chat-model discovery view. The Hub tags every repo
                // with a chat template `conversational`; `pipeline_tag=text-generation` would
                // drop the multimodal chat models (Gemma 4, Qwen3.8: `image-text-to-text`),
                // which are most of the top GGUF chat downloads. Several `filter`s must all hold.
                query_pairs.append_pair("filter", "conversational");
            }
            if let Some(cursor) = cursor {
                query_pairs.append_pair("cursor", cursor);
            }
            query_pairs
                .append_pair("limit", &limit.to_string())
                .append_pair("sort", "downloads")
                .append_pair("direction", "-1")
                .append_pair("full", "true");
        }
        let resp = self
            .client
            .get(url)
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(map_reqwest_err)?;
        let resp = finish_response(resp).await?;
        let next_cursor = next_cursor_from_link_header(
            resp.headers()
                .get(reqwest::header::LINK)
                .and_then(|v| v.to_str().ok()),
        );
        let hits = resp
            .json::<Vec<RawModelInfo>>()
            .await
            .map_err(|e| HaexError::Network {
                reason: format!("parse search response: {e}"),
            })?;
        Ok((hits, next_cursor))
    }

    pub(super) async fn repo_info(
        &self,
        repo_id: &str,
        revision: Option<&str>,
    ) -> Result<RawModelInfo> {
        let extra: &[&str] = match revision {
            Some(r) => &["revision", r],
            None => &[],
        };
        let url = build_path_url(
            &self.base_url,
            &["api".to_string(), "models".to_string()],
            repo_id,
            extra,
        )?;
        let resp = self
            .client
            .get(url)
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(map_reqwest_err)?;
        let resp = finish_response(resp).await?;
        resp.json::<RawModelInfo>()
            .await
            .map_err(|e| HaexError::Network {
                reason: format!("parse repo info response: {e}"),
            })
    }

    pub(super) async fn tree(
        &self,
        repo_id: &str,
        revision_sha: &str,
    ) -> Result<Vec<RawTreeEntry>> {
        let url = build_path_url(
            &self.base_url,
            &["api".to_string(), "models".to_string()],
            repo_id,
            &["tree", revision_sha],
        )?;
        let resp = self
            .client
            .get(url)
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(map_reqwest_err)?;
        let resp = finish_response(resp).await?;
        resp.json::<Vec<RawTreeEntry>>()
            .await
            .map_err(|e| HaexError::Network {
                reason: format!("parse tree response: {e}"),
            })
    }

    /// Fetches the first `max_bytes` of a file via an HTTP Range request —
    /// used only for the Entscheidung-9 GGUF-header safety fallback, never
    /// for a full model download (that always goes through
    /// `download::download_to_file` against [`resolve_download_url`](super::resolve_download_url)).
    pub async fn fetch_header_bytes(
        &self,
        repo_id: &str,
        revision_sha: &str,
        filename: &str,
        max_bytes: u64,
    ) -> Result<Vec<u8>> {
        let url = build_path_url(
            &self.base_url,
            &["".to_string()],
            repo_id,
            &["resolve", revision_sha, filename],
        )?;
        let resp = self
            .client
            .get(url)
            .timeout(REQUEST_TIMEOUT)
            .header(
                reqwest::header::RANGE,
                format!("bytes=0-{}", max_bytes.saturating_sub(1)),
            )
            .send()
            .await
            .map_err(map_reqwest_err)?;
        let resp = finish_response(resp).await?;
        if resp.status() != StatusCode::PARTIAL_CONTENT {
            return Err(HaexError::HttpStatus {
                status: resp.status().as_u16(),
                reason: "range request must return HTTP 206 Partial Content".into(),
            });
        }
        if resp
            .content_length()
            .is_some_and(|length| length > max_bytes)
        {
            return Err(HaexError::HttpStatus {
                status: resp.status().as_u16(),
                reason: format!("range response exceeds the {max_bytes}-byte header limit"),
            });
        }

        let mut stream = resp.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(map_reqwest_err)?;
            let remaining = max_bytes.saturating_sub(bytes.len() as u64);
            if remaining == 0 {
                break;
            }
            let take = remaining.min(chunk.len() as u64) as usize;
            bytes.extend_from_slice(&chunk[..take]);
            if take < chunk.len() {
                break;
            }
        }
        Ok(bytes)
    }
}
