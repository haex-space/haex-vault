//! How requests to a Blossom-Server are signed, sent and answered, including the stall watch and the server's refusals.

use super::{total_limit, BlossomError, Patience, Result, AUTH_KIND, AUTH_VALID};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use nostr::event::{EventBuilder, FinalizeEvent, Kind, Tag};
use nostr::key::Keys;
use nostr::types::Timestamp;
use reqwest::Url;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::time::Instant;

/// BUD-11 requires base64url without padding. The two public servers we tested only accept standard
/// base64, so keep that compatibility exception scoped to those hosts.
pub(super) fn authorization(
    server: &Url,
    signer: &Keys,
    action: &str,
    sha256: &str,
    content: &str,
) -> Result<String> {
    let expiration = Timestamp::from_secs(Timestamp::now().as_secs() + AUTH_VALID.as_secs());
    let event = EventBuilder::new(Kind::Custom(AUTH_KIND), content)
        .tag(Tag::custom("t", [action]))
        .tag(Tag::custom("x", [sha256]))
        .tag(Tag::expiration(expiration))
        .finalize(signer)
        .map_err(|_| BlossomError::Network)?;
    let json = serde_json::to_vec(&event).map_err(|_| BlossomError::Network)?;
    let encoded = match server.host_str() {
        Some("nostr.download" | "files.sovbit.host") => STANDARD.encode(json),
        _ => URL_SAFE_NO_PAD.encode(json),
    };
    Ok(format!("Nostr {encoded}"))
}

pub(super) async fn send(
    request: reqwest::RequestBuilder,
    limit: Duration,
) -> Result<reqwest::Response> {
    match tokio::time::timeout(limit, request.timeout(limit).send()).await {
        Err(_) => Err(BlossomError::TimedOut),
        Ok(result) => answer(result),
    }
}

/// A transport answer as this client's result: a timeout, a failure, a redirect (never followed).
pub(super) fn answer(
    result: std::result::Result<reqwest::Response, reqwest::Error>,
) -> Result<reqwest::Response> {
    match result {
        Err(error) if error.is_timeout() => Err(BlossomError::TimedOut),
        Err(_) => Err(BlossomError::Network),
        Ok(response) if response.status().is_redirection() => Err(BlossomError::Network),
        Ok(response) => Ok(response),
    }
}

/// Runs `operation` (an upload whose body is read by the connection, counted in `moved`) and gives
/// up when `moved` stands still for the stall time, when the answer to a finished body takes
/// longer than the answer time, or after the total allowance of `size` bytes. `progress` hears
/// `moved` as it grows.
pub(super) async fn standing_still_fails<T>(
    operation: impl std::future::Future<Output = T>,
    moved: &AtomicU64,
    size: u64,
    patience: Patience,
    progress: &mut (dyn FnMut(u64) + Send),
) -> Result<(T, Instant)> {
    tokio::pin!(operation);
    let until = Instant::now() + total_limit(size);
    let (mut last, mut since) = (0, Instant::now());
    let mut tick = tokio::time::interval(
        (patience.stall / 4).clamp(Duration::from_millis(20), Duration::from_millis(500)),
    );
    loop {
        tokio::select! {
            output = &mut operation => return Ok((output, until)),
            _ = tick.tick() => {
                let now = moved.load(Ordering::Relaxed);
                if now != last {
                    (last, since) = (now, Instant::now());
                    progress(now);
                }
                let waiting_for = patience.stall.min(patience.answer);
                if since.elapsed() >= waiting_for || Instant::now() >= until {
                    return Err(BlossomError::TimedOut);
                }
            }
        }
    }
}

/// A `4xx`/`5xx` answer as a refusal with the server's `X-Reason`.
pub(super) fn refused(response: &reqwest::Response) -> Option<BlossomError> {
    let status = response.status();
    if status.is_success() {
        return None;
    }
    let reason = response
        .headers()
        .get("X-Reason")
        .and_then(|value| value.to_str().ok())
        .map(|reason| reason.chars().take(200).collect());
    Some(BlossomError::Refused {
        status: status.as_u16(),
        reason,
    })
}

pub(super) async fn read(
    mut response: reqwest::Response,
    max: usize,
    deadline: Instant,
    progress: &mut (dyn FnMut(u64) + Send),
) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = tokio::time::timeout_at(deadline, response.chunk())
        .await
        .map_err(|_| BlossomError::TimedOut)?
        .map_err(|_| BlossomError::Network)?
    {
        if body.len() + chunk.len() > max {
            return Err(BlossomError::TooLarge);
        }
        body.extend_from_slice(&chunk);
        progress(body.len() as u64);
    }
    Ok(body)
}
