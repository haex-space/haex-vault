use serde_json::{json, Value};

use crate::agent_host::host::store::StoreError;
use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::protocol::limits::MAX_RECOVERY_ITEM_BYTES;

/// Where a session was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// By a `start` command at this host.
    Host,
    Vscode,
    Cli,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Vscode => "vscode",
            Self::Cli => "cli",
        }
    }
}

/// What the host knows when it creates a session; the id and the time are given by the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSession {
    pub title: String,
    pub agent: String,
    pub project: String,
    pub branch: Option<String>,
    pub origin: Origin,
    /// 1 to 3 (FR-011).
    pub level: u8,
    /// Set for a copy of another session.
    pub parent_id: Option<String>,
}

/// The longest prefix of `text` of at most `max` bytes that ends at a character boundary, and
/// whether something was cut off.
pub fn shorten(text: &str, max: usize) -> (&str, bool) {
    if text.len() <= max {
        return (text, false);
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}

/// Whether an event of `kind` with `body` stays within `MAX_RECOVERY_ITEM_BYTES` as an item of a
/// recovery page, with the largest number and time it could carry.
pub(crate) fn fits_recovery_item(kind: MessageType, body: &Value) -> Result<bool, StoreError> {
    let item = json!({
        "seq": u64::MAX,
        "type": kind.as_str(),
        "body": body,
        "createdAt": i64::MAX,
    });
    Ok(serde_json::to_vec(&item)?.len() <= MAX_RECOVERY_ITEM_BYTES)
}
