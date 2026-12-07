//! Downloads a blob and checks its hash piece by piece as it arrives.

use super::{
    allowed_scheme, answer, refused, total_limit, BlossomError, Patience, Result, Server, SHORT,
};
use crate::remote_storage::address::Resolver;
use crate::remote_storage::http::pinned_client;
use crate::remote_storage::EndpointScope;
use crate::sync::keys::hex;
use reqwest::{StatusCode, Url};
use sha2::{Digest, Sha256};
use tokio::time::Instant;

/// A blob on its way down, checked as it comes: [`Self::chunk`] answers its bytes one piece at a
/// time and, once the last one is in, whether they hashed to the name the message gave. The caller
/// must treat what it wrote as unconfirmed until `chunk` has answered `None`.
pub struct Download {
    pub(super) response: reqwest::Response,
    pub(super) hasher: Sha256,
    pub(super) expected: String,
    pub(super) max: u64,
    pub(super) received: u64,
    pub(super) patience: Patience,
    pub(super) until: Instant,
}

impl Download {
    /// The bytes received so far.
    pub fn received(&self) -> u64 {
        self.received
    }

    /// The next piece, or `None` when the blob is complete and is the one with the hash that was
    /// named. Fails after [`Patience::stall`] without a byte, past the total allowance, above the
    /// size the caller allows and when the hash is another.
    pub async fn chunk(&mut self) -> Result<Option<Vec<u8>>> {
        if Instant::now() >= self.until {
            return Err(BlossomError::TimedOut);
        }
        let limit = (Instant::now() + self.patience.stall).min(self.until);
        let piece = tokio::time::timeout_at(limit, self.response.chunk())
            .await
            .map_err(|_| BlossomError::TimedOut)?
            .map_err(|_| BlossomError::Network)?;
        let Some(piece) = piece else {
            return if hex(&self.hasher.clone().finalize()).eq_ignore_ascii_case(&self.expected) {
                Ok(None)
            } else {
                Err(BlossomError::Mismatch)
            };
        };
        self.received += piece.len() as u64;
        if self.received > self.max {
            return Err(BlossomError::TooLarge);
        }
        self.hasher.update(&piece);
        Ok(Some(piece.to_vec()))
    }
}

/// Starts the download of the blob at `url` (from a message) with hash `sha256`, at most `max`
/// bytes. `own` is the user's own server: only there may a local address be reached.
pub async fn download(
    url: &str,
    sha256: &str,
    max: u64,
    own: Option<&Server>,
    resolver: &dyn Resolver,
) -> Result<Download> {
    let url = Url::parse(url).map_err(|_| BlossomError::NotAllowed)?;
    if !allowed_scheme(&url) || !names_blob(&url, sha256) {
        return Err(BlossomError::NotAllowed);
    }
    let scope = match own.filter(|server| server.same_origin(&url)) {
        Some(server) => server.scope,
        None => EndpointScope::Public,
    };
    let patience = own.map_or_else(Patience::default, |server| server.patience);
    let client = checked_client(&url, scope, resolver).await?;
    // `send()` also configures reqwest's whole-request timeout, which would cap a progressing
    // response body. Here only waiting for the headers gets the answer deadline; `Download::chunk`
    // applies the stall and size-based deadlines to the body.
    let response = match tokio::time::timeout(patience.answer, client.get(url).send()).await {
        Err(_) => return Err(BlossomError::TimedOut),
        Ok(result) => answer(result)?,
    };
    if response.status() == StatusCode::NOT_FOUND {
        return Err(BlossomError::Gone);
    }
    if let Some(refusal) = refused(&response) {
        return Err(refusal);
    }
    if response.content_length().is_some_and(|length| length > max) {
        return Err(BlossomError::TooLarge);
    }
    Ok(Download {
        response,
        hasher: Sha256::new(),
        expected: sha256.to_owned(),
        max,
        received: 0,
        patience,
        until: Instant::now() + total_limit(max),
    })
}

/// Resolves and pins an endpoint within the same 30-second connection allowance as the request.
pub(super) async fn checked_client(
    url: &Url,
    scope: EndpointScope,
    resolver: &dyn Resolver,
) -> Result<reqwest::Client> {
    tokio::time::timeout(SHORT, pinned_client(url, scope, resolver))
        .await
        .map_err(|_| BlossomError::TimedOut)?
        .map_err(|_| BlossomError::NotAllowed)
}

/// The last path segment of a blob address is its hash, with or without an extension (BUD-01).
pub(super) fn names_blob(url: &Url, sha256: &str) -> bool {
    url.path_segments()
        .and_then(|mut segments| segments.next_back())
        .map(|last| last.split('.').next().unwrap_or_default())
        .is_some_and(|name| name.eq_ignore_ascii_case(sha256))
}

#[cfg(test)]
#[path = "download_test_support.rs"]
mod test_support;
