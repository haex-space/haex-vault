//! The JSON inside a chat rumor (spec 072 contracts/nostr-chat.md, research R2, R5): the envelope of
//! kind 24120 and the receipt of kind 24121. Both carry the sender's current vault address so every
//! receiver knows the sender's devices and Nostr-Relays without a lookup.
//!
//! This build knows the envelope type `message` with text and file attachments (US3); contact
//! attachments (US6) and group types (US4) join with their slices. A rumor of an unknown type does not decode and is dropped by the
//! receiver, like one of an unknown `v`.

use nostr::event::Kind;
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::files::share::store::{check_vault, MAX_NAME_CHARS as MAX_SHARE_NAME_CHARS};
use crate::sync::keys::random_bytes;

/// The rumor kind of chat events.
pub const CHAT_KIND: Kind = Kind::Custom(24120);
/// The rumor kind of receipts.
pub const RECEIPT_KIND: Kind = Kind::Custom(24121);
/// The one envelope version this build reads and writes.
pub const VERSION: u8 = 1;
/// The longest text of a message or note, in characters (research R2, amended 2026-11-20). A
/// message that does not fit one wrap travels as a message file (see [`FileAttachment::inline`]).
pub const MAX_TEXT_CHARS: usize = 1_000_000;
/// The preview of a text whose message travels as a file: its first characters, in the message's
/// `text`.
pub const PREVIEW_CHARS: usize = 1_000;
/// The largest message file a receiver honours (research R2 as amended 2026-12-23): a text at
/// [`MAX_TEXT_CHARS`] whose every character JSON escapes to 6 bytes, with its attachments, fits.
pub const MAX_MESSAGE_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// The name of the file that carries a whole message.
pub const MESSAGE_FILE_NAME: &str = "message.json";
/// The mime type of the file that carries a whole message.
pub const MESSAGE_MIME: &str = "application/vnd.haex.chat-message+json";
/// The most attachments of one message (contracts/nostr-chat.md).
pub const MAX_ATTACHMENTS: usize = 10;

/// Whom an event is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum To {
    /// A direct conversation: the other vault, hex. For a receipt: the original sender's vault.
    Direct(String),
    /// A group conversation (US4).
    Group(String),
    /// The notes of the sender: the own vault, hex (FR-002b). Only the own devices accept it.
    Note(String),
}

/// The content of a message (contracts/nostr-chat.md `type: "message"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageBody {
    /// May be empty when the message has attachments.
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    /// Files the sender shares instead of uploading (spec 125). A build that does not know the field
    /// shows `text`; one that does shows the cards instead of it.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "valid_shares"
    )]
    pub file_shares: Vec<FileShareRef>,
}

/// A share card: names a file share of the vault that signed the message and grants nothing
/// (spec 125 contracts/chat-share-card.md). Name, type and size are the sender's word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileShareRef {
    /// The file share's id at the sender's vault, a UUID.
    pub share: String,
    /// The endpoint id of the device that serves it, hex.
    pub device: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
}

impl FileShareRef {
    /// Whether a recipient takes the reference; it skips any other.
    pub fn is_valid(&self) -> bool {
        let short = |text: &str| text.chars().count() <= MAX_SHARE_NAME_CHARS;
        Uuid::parse_str(&self.share).is_ok_and(|id| id.to_string() == self.share)
            && check_vault(&self.device).is_ok()
            && !self.name.trim().is_empty()
            && short(&self.name)
            && short(&self.mime)
    }
}

/// The references that parse and are valid: a bad one costs neither the message nor the others.
fn valid_shares<'de, D: Deserializer<'de>>(
    from: D,
) -> std::result::Result<Vec<FileShareRef>, D::Error> {
    let raw = serde_json::Value::deserialize(from)?;
    let serde_json::Value::Array(entries) = raw else {
        return Ok(Vec::new());
    };
    Ok(entries
        .into_iter()
        .filter_map(|entry| serde_json::from_value::<FileShareRef>(entry).ok())
        .filter(FileShareRef::is_valid)
        .collect())
}

/// One attachment of a message, by its `kind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Attachment {
    File(FileAttachment),
}

/// A file: a copy on a Blossom-Server, encrypted with `blossom.key` (research R11, R12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileAttachment {
    pub name: String,
    pub mime: String,
    /// Plaintext bytes.
    pub size: u64,
    /// Plaintext SHA-256, hex.
    pub sha256: String,
    pub blossom: BlobRef,
    /// The file is the whole message, its text and its attachments as a [`MessageBody`], and `text`
    /// only the preview (research R2 as amended 2026-12-23). A receiver honours it only for the
    /// sole attachment of a message, of [`MESSAGE_MIME`], up to [`MAX_MESSAGE_FILE_BYTES`]; absent
    /// means an ordinary file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inline: bool,
}

/// Where the encrypted copy is and how to open it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobRef {
    pub url: String,
    /// Ciphertext SHA-256, hex: the blob's name on the server.
    pub sha256: String,
    /// The AES-256 key, hex.
    pub key: String,
}

/// What an envelope carries, by its `type`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "body")]
pub enum Body {
    #[serde(rename = "message")]
    Message(MessageBody),
}

/// A chat event (kind 24120).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub v: u8,
    /// 128 bits, hex, random: names the event in message ids and receipts (research R4).
    pub id: String,
    #[serde(flatten)]
    pub body: Body,
    /// The sender's time, milliseconds.
    pub at: i64,
    /// The sender's vault identity, hex.
    pub from: String,
    /// The sender's signed vault address, `haex:card:` text.
    pub card: String,
    pub to: To,
}

/// The receiving vault's answer to a sender (spec 099 contracts/nostr-chat-gate.md): it may write
/// now, or it may not (a declined request or a blocked contact; the sender does not learn which).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    Accepted,
    Blocked,
}

impl Answer {
    /// The value stored in `chat_gate_notices_no_sync.answer`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Blocked => "blocked",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "accepted" => Some(Self::Accepted),
            "blocked" => Some(Self::Blocked),
            _ => None,
        }
    }
}

/// A receipt (kind 24121): which events of the original sender arrived or were read, or with
/// `answer` the receiving vault's answer to it (spec 099).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub v: u8,
    /// The receiver's vault identity, hex.
    pub from: String,
    pub card: String,
    pub thread: To,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delivered: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub read: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Answer>,
    /// Monotonic per-peer answer counter assigned by the answering device (spec 099 review R2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_sequence: Option<i64>,
    /// Synced vault-wide revision of this answer decision, ordered as a haex-crdt HLC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_decision_hlc: Option<String>,
}

/// A fresh event id: 128 random bits, hex.
pub fn new_event_id() -> String {
    crate::sync::keys::hex(&*random_bytes::<16>())
}

/// The text of a message, trimmed, refused when empty or over [`MAX_TEXT_CHARS`] (research R2).
pub fn checked_text(text: &str) -> Result<&str> {
    let text = text.trim();
    if text.is_empty() {
        return Err(HaexError::InvalidInput {
            reason: "a message needs a text".into(),
        });
    }
    // Every character is at least one byte: only a text this long can be over the limit.
    if text.len() > MAX_TEXT_CHARS && text.chars().count() > MAX_TEXT_CHARS {
        return Err(too_long());
    }
    Ok(text)
}

/// The first characters of `text` for its message when the text itself travels as a file: at most
/// [`PREVIEW_CHARS`] with the closing `…`, cut at the last whitespace before the limit (at the limit
/// when there is none). A text that is short enough stays whole.
pub fn preview(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= PREVIEW_CHARS {
        return text.to_owned();
    }
    let end = text
        .char_indices()
        .nth(PREVIEW_CHARS - 1)
        .map_or(text.len(), |(at, _)| at);
    let window = &text[..end];
    let cut = window
        .rfind(char::is_whitespace)
        .filter(|at| *at > 0)
        .map_or(window, |at| &window[..at]);
    format!("{}…", cut.trim_end())
}

/// The text of a message with `attachments`: trimmed, may be empty only when there are some (at
/// most [`MAX_ATTACHMENTS`]).
pub fn checked_body(text: &str, attachments: usize) -> Result<&str> {
    if attachments > MAX_ATTACHMENTS {
        return Err(HaexError::InvalidInput {
            reason: "chat.file.tooMany".into(),
        });
    }
    if attachments > 0 && text.trim().is_empty() {
        return Ok("");
    }
    checked_text(text)
}

/// A message from `from` (hex) to the direct conversation with `to` (hex), checked against the
/// limits of research R2.
pub fn message(
    text: &str,
    attachments: Vec<Attachment>,
    from: &str,
    card: &str,
    to: To,
    at: i64,
) -> Result<Envelope> {
    let text = checked_body(text, attachments.len())?;
    Ok(Envelope {
        v: VERSION,
        id: new_event_id(),
        body: Body::Message(MessageBody {
            text: text.to_owned(),
            attachments,
            file_shares: Vec::new(),
        }),
        at,
        from: from.to_owned(),
        card: card.to_owned(),
        to,
    })
}

/// The bytes of the message file that carries `text` and `attachments` whole when their message
/// does not fit one wrap (research R2 as amended 2026-12-23); "chat.error.tooLong" over
/// [`MAX_MESSAGE_FILE_BYTES`].
pub fn message_file(text: &str, attachments: &[Attachment]) -> Result<Vec<u8>> {
    let body = MessageBody {
        text: checked_body(text, attachments.len())?.to_owned(),
        attachments: attachments.to_vec(),
        file_shares: Vec::new(),
    };
    let bytes = serde_json::to_vec(&body).map_err(|e| HaexError::InvalidInput {
        reason: format!("the message file does not encode: {e}"),
    })?;
    if bytes.len() as u64 > MAX_MESSAGE_FILE_BYTES {
        return Err(too_long());
    }
    Ok(bytes)
}

/// The message a received message file carries; "chat.file.damaged" when it does not decode, is
/// over the bounds of a message or carries a message file itself.
pub fn read_message_file(bytes: &[u8]) -> Result<MessageBody> {
    let damaged = || HaexError::InvalidInput {
        reason: "chat.file.damaged".into(),
    };
    if bytes.len() as u64 > MAX_MESSAGE_FILE_BYTES {
        return Err(damaged());
    }
    let body: MessageBody = serde_json::from_slice(bytes).map_err(|_| damaged())?;
    let text = checked_body(&body.text, body.attachments.len()).map_err(|_| damaged())?;
    if text != body.text {
        return Err(damaged());
    }
    let nested = body
        .attachments
        .iter()
        .any(|Attachment::File(file)| file.inline);
    if nested
        || body.attachments.len() > MAX_ATTACHMENTS
        || body.text.chars().count() > MAX_TEXT_CHARS
    {
        return Err(damaged());
    }
    Ok(body)
}

/// The JSON of an event or receipt. Its size is checked as the plaintext of the ratchet message
/// that carries it (spec 095, `ratchet::wire::Plaintext::encode`).
pub fn encode<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| HaexError::InvalidInput {
        reason: format!("the chat event does not encode: {e}"),
    })
}

/// "chat.error.tooLong": a text over [`MAX_TEXT_CHARS`] (FR-012).
pub fn too_long() -> HaexError {
    HaexError::InvalidInput {
        reason: "chat.error.tooLong".into(),
    }
}

/// "chat.error.tooLarge": what does not fit one wrap (FR-012).
pub fn too_large() -> HaexError {
    HaexError::InvalidInput {
        reason: "chat.error.tooLarge".into(),
    }
}

#[cfg(test)]
#[path = "envelope_tests.rs"]
mod tests;
