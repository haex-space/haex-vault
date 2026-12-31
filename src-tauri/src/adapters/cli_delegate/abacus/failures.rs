//! The reasons an Abacus request ends with when it cannot run, and the readers that turn the program's last words and stderr into an error.

use super::super::codex::MAX_STDERR_BYTES;
use crate::adapters::AdapterError;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt};

/// The reasons an Abacus request ends with that the frontend words (`errors.delegate.*`).
pub(in super::super) const NOT_CONNECTED: &str = "delegate.not_connected: abacusai";

pub(in super::super) const CREDENTIAL_REFUSED: &str = "delegate.credential_refused: abacusai";

/// The `Unavailable` error of a request that has no credential in this scope.
pub(in super::super) fn not_connected() -> AdapterError {
    AdapterError::Unavailable {
        reason: NOT_CONNECTED.into(),
    }
}

/// The `Unavailable` error of a request whose credential the service refused: the person connects
/// again, nothing is retried and no other backend is tried.
pub(in super::super) fn credential_refused() -> AdapterError {
    AdapterError::Unavailable {
        reason: CREDENTIAL_REFUSED.into(),
    }
}

/// `error` with the id of the account it is about (spec 128 research R7), so that the chat names
/// that account and not only the vendor. Other errors stay as they are.
pub(in super::super) fn for_account(
    error: AdapterError,
    account: Option<uuid::Uuid>,
) -> AdapterError {
    match (error, account) {
        (AdapterError::Unavailable { reason }, Some(account))
            if reason == NOT_CONNECTED || reason == CREDENTIAL_REFUSED =>
        {
            AdapterError::Unavailable {
                reason: reason_for_account(&reason, Some(account)),
            }
        }
        (error, _) => error,
    }
}

/// `reason` followed by the id of the account, when there is one.
pub(in super::super) fn reason_for_account(reason: &str, account: Option<uuid::Uuid>) -> String {
    match account {
        Some(account) => format!("{reason}: {account}"),
        None => reason.to_owned(),
    }
}

/// The reason the program gave for ending with exit 1: the `reason` of the last line of stderr
/// that is `{"type":"fatal","reason":...}`.
pub(in super::super) fn fatal_reason(stderr: &str) -> Option<String> {
    let reason = stderr
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
        .find(|value| value.get("type").and_then(Value::as_str) == Some("fatal"))
        .and_then(|value| {
            value
                .get("reason")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })?;
    matches!(
        reason.as_str(),
        "not_authenticated"
            | "access_denied"
            | "network_unreachable"
            | "no_models"
            | "invalid_config"
            | "startup_timeout"
            | "internal"
    )
    .then_some(reason)
}

/// Keeps the end of stderr, where the CLI writes its final fatal record, within the same bound as
/// other delegate stderr readers.
pub(in super::super) async fn read_stderr_tail<R: AsyncRead + Unpin>(mut reader: R) -> Vec<u8> {
    let mut output = Vec::new();
    let mut buffer = [0_u8; 4096];
    while let Ok(read) = reader.read(&mut buffer).await {
        if read == 0 {
            break;
        }
        if read >= MAX_STDERR_BYTES {
            output.clear();
            output.extend_from_slice(&buffer[read - MAX_STDERR_BYTES..read]);
            continue;
        }
        let overflow = output
            .len()
            .saturating_add(read)
            .saturating_sub(MAX_STDERR_BYTES);
        if overflow > 0 {
            output.drain(..overflow);
        }
        output.extend_from_slice(&buffer[..read]);
    }
    output
}

/// What a program that ended before its first line comes to for the person: a refused credential
/// leads back to connecting; the rest names the reason, never the program's own text.
pub(in super::super) fn startup_error(stderr: &[u8]) -> AdapterError {
    let text = String::from_utf8_lossy(stderr);
    match fatal_reason(&text).as_deref() {
        Some("not_authenticated" | "access_denied") => credential_refused(),
        Some("network_unreachable") => AdapterError::Http {
            reason: "abacusai: the Abacus service cannot be reached".into(),
        },
        Some(reason @ ("no_models" | "invalid_config" | "startup_timeout" | "internal")) => {
            AdapterError::Http {
                reason: format!("abacusai: {reason}"),
            }
        }
        _ => AdapterError::Http {
            reason: "abacusai ended before it answered".into(),
        },
    }
}
