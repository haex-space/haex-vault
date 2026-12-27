//! The messages of a contact conversation for the window (spec 072 US2, FR-021, FR-024,
//! contracts/ipc.md `chat_peer_messages_list`): ordered by `sort_at`, own ones with their delivery
//! state derived from the set-once columns (data-model.md "Derived state").

use std::collections::HashMap;

use haex_crdt::rusqlite::params;
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

use super::outbox::FailReason;
use super::settings;
use super::store::{self, ConversationKind};
use crate::error::Result;
use crate::storage::query::Query;

/// Where an own message stands (data-model.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "ChatDeliveryState"
)]
#[serde(rename_all = "camelCase")]
pub enum DeliveryState {
    Waiting,
    Sent,
    Delivered,
    Read,
    Failed,
}

/// One message of a contact conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "ChatPeerMessage"
)]
#[serde(rename_all = "camelCase")]
pub struct PeerMessage {
    pub id: String,
    pub sender_vault: String,
    /// Written by this vault (on any own device).
    pub own: bool,
    /// With share cards it says what they show, for versions that do not know them.
    pub text: Option<String>,
    #[ts(type = "number")]
    pub sent_at: i64,
    #[ts(type = "number")]
    pub sort_at: i64,
    /// Own messages only.
    pub delivery: Option<DeliveryState>,
    /// `noRelay`, `noDevices`, `tooLarge` when the delivery failed.
    pub failed_reason: Option<String>,
    /// The files of the message, in their order (US3).
    pub attachments: Vec<PeerAttachment>,
    /// The share cards of the message, in their order (spec 125).
    pub shares: Vec<PeerShare>,
}

/// A file the sender shares with this conversation instead of uploading it (spec 125).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "ChatPeerShare"
)]
#[serde(rename_all = "camelCase")]
pub struct PeerShare {
    pub id: String,
    /// The file share's id at the sender's vault.
    pub share_id: String,
    pub name: Option<String>,
    pub mime: Option<String>,
    #[ts(type = "number")]
    pub size: i64,
    /// Own messages only: whether the conversation's vault still has access to the file.
    pub active: Option<bool>,
    /// The access was ended on another own device and the one that serves the file does not know yet,
    /// so the other vault can still read it.
    pub ending: bool,
}

/// A file of a message and where its copy on this device stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "ChatPeerAttachment"
)]
#[serde(rename_all = "camelCase")]
pub struct PeerAttachment {
    pub id: String,
    pub name: Option<String>,
    pub mime: Option<String>,
    #[ts(type = "number")]
    pub size: i64,
    /// On this device: `pending` (above the download limit), `downloading`, `stored`, `failed`,
    /// `gone` (no longer on the server); `None` until this device looked at it.
    pub state: Option<String>,
    #[ts(type = "number")]
    pub bytes_done: i64,
    /// The code of the last failure (`blossom:…`).
    pub error: Option<String>,
    /// The file is the full text of the message, whose `text` is a preview (research R2).
    pub inline: bool,
}

/// The columns of one delivery row.
#[derive(Debug, Clone, Copy, Default)]
struct Stamps {
    sent: bool,
    delivered: bool,
    read: bool,
    failed: bool,
    /// The recipient answered that it takes no messages from this vault (spec 099 FR-010): not
    /// delivered, also when a Nostr-Relay took the message.
    blocked: bool,
}

impl Stamps {
    /// failed > read > delivered > sent > waiting; a later `sent_at` clears a failure, except the
    /// recipient's answer "blocked", which only its answer "accepted" clears.
    fn state(self, show_read: bool) -> DeliveryState {
        if self.failed && (!self.sent || self.blocked) {
            DeliveryState::Failed
        } else if self.read && show_read {
            DeliveryState::Read
        } else if self.delivered || self.read {
            DeliveryState::Delivered
        } else if self.sent {
            DeliveryState::Sent
        } else {
            DeliveryState::Waiting
        }
    }
}

impl DeliveryState {
    /// How far a message got, for the least advanced of several recipients: a failure is below
    /// everything else.
    fn progress(self) -> u8 {
        match self {
            Self::Failed => 0,
            Self::Waiting => 1,
            Self::Sent => 2,
            Self::Delivered => 3,
            Self::Read => 4,
        }
    }
}

/// Where the newest message of `thread_id` stands when `own` (hex) wrote it, for the list: the
/// least advanced state over its recipients, `None` when someone else wrote it or there is none.
pub(super) fn last_delivery(
    q: &mut impl Query,
    own: &str,
    thread_id: &str,
    show_read: bool,
) -> Result<Option<DeliveryState>> {
    let newest: Option<(String, String)> = q.query_row(
        "SELECT m.id, m.sender_vault FROM chat_peer_messages m WHERE m.thread_id = ?1 \
         ORDER BY m.sort_at DESC, m.id DESC LIMIT 1",
        params![thread_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((message_id, sender)) = newest else {
        return Ok(None);
    };
    if sender != own {
        return Ok(None);
    }
    let states = q.query_map(
        "SELECT d.sent_at IS NOT NULL, d.delivered_at IS NOT NULL, d.read_at IS NOT NULL, \
           d.failed_at IS NOT NULL, d.failed_reason \
         FROM chat_deliveries d WHERE d.message_id = ?1",
        params![message_id],
        |row| {
            let reason: Option<String> = row.get(4)?;
            Ok(Stamps {
                sent: row.get(0)?,
                delivered: row.get(1)?,
                read: row.get(2)?,
                failed: row.get(3)?,
                blocked: reason.as_deref() == Some(FailReason::Blocked.code()),
            }
            .state(show_read))
        },
    )?;
    Ok(Some(
        states
            .into_iter()
            .min_by_key(|state| state.progress())
            .unwrap_or(DeliveryState::Waiting),
    ))
}

/// How many messages one page holds when the window names no limit.
pub const PAGE: u32 = 200;

/// A page of messages: the newest `limit` older than the message `before` names by its `sort_at` and
/// id (all when `None`). The id is needed because messages can share a `sort_at`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub before: Option<(i64, Uuid)>,
    pub limit: u32,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            before: None,
            limit: PAGE,
        }
    }
}

/// A page of the messages of `thread_id` for the vault `own` (hex), oldest first. The _read_ state
/// shows only while read receipts are on (FR-024, reciprocal).
pub fn list(
    q: &mut impl Query,
    own: &str,
    thread_id: Uuid,
    page: Page,
) -> Result<Vec<PeerMessage>> {
    let show_read = settings::read_receipts(q)?;
    // Notes are never delivered, so they have no delivery state at all (FR-002b).
    let note = store::kind_of(q, thread_id)? == Some(ConversationKind::Note);
    let rows = q.query_map(
        "SELECT m.id, m.sender_vault, m.text, m.sent_at, m.sort_at, \
           d.sent_at IS NOT NULL, d.delivered_at IS NOT NULL, d.read_at IS NOT NULL, \
           d.failed_at IS NOT NULL, d.failed_reason, d.id IS NOT NULL \
         FROM chat_peer_messages m \
         LEFT JOIN chat_deliveries d ON d.message_id = m.id \
         WHERE m.thread_id = ?1 AND (?2 IS NULL OR (m.sort_at, m.id) < (?2, ?3)) \
         ORDER BY m.sort_at DESC, m.id DESC LIMIT ?4",
        params![
            thread_id.to_string(),
            page.before.map(|(sort_at, _)| sort_at),
            page.before.map(|(_, id)| id.to_string()),
            page.limit
        ],
        |row| {
            let sender_vault: String = row.get(1)?;
            let own_message = sender_vault == own;
            let reason: Option<String> = row.get(9)?;
            let stamps = Stamps {
                sent: row.get(5)?,
                delivered: row.get(6)?,
                read: row.get(7)?,
                failed: row.get(8)?,
                blocked: reason.as_deref() == Some(FailReason::Blocked.code()),
            };
            let has_delivery: bool = row.get(10)?;
            let delivery = (own_message && has_delivery).then(|| stamps.state(show_read));
            Ok(PeerMessage {
                id: row.get(0)?,
                own: own_message,
                sender_vault,
                text: row.get(2)?,
                sent_at: row.get(3)?,
                sort_at: row.get(4)?,
                failed_reason: if delivery == Some(DeliveryState::Failed) {
                    reason
                } else {
                    None
                },
                delivery: delivery.or((own_message && !note).then_some(DeliveryState::Waiting)),
                attachments: Vec::new(),
                shares: Vec::new(),
            })
        },
    )?;
    let mut rows = rows;
    rows.reverse();
    if !rows.is_empty() {
        let mut files = attachments(q, thread_id)?;
        let mut cards = shares(q, own, thread_id)?;
        for message in &mut rows {
            if let Some(found) = files.remove(&message.id) {
                message.attachments = found;
            }
            if let Some(found) = cards.remove(&message.id) {
                message.shares = found;
            }
        }
    }
    Ok(rows)
}

/// The attachments of a conversation's messages by message id, each in its order.
fn attachments(
    q: &mut impl Query,
    thread_id: Uuid,
) -> Result<HashMap<String, Vec<PeerAttachment>>> {
    let rows = q.query_map(
        "SELECT a.message_id, a.id, a.name, a.mime, COALESCE(a.size, 0), f.state, \
           COALESCE(f.bytes_done, 0), f.error, a.inline \
         FROM chat_attachments a \
         JOIN chat_peer_messages m ON m.id = a.message_id \
         LEFT JOIN chat_attachment_files_no_sync f ON f.attachment_id = a.id \
         WHERE m.thread_id = ?1 AND a.kind = 'file'",
        params![thread_id.to_string()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                PeerAttachment {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    mime: row.get(3)?,
                    size: row.get(4)?,
                    state: row.get(5)?,
                    bytes_done: row.get(6)?,
                    error: row.get(7)?,
                    inline: row.get::<_, i64>(8)? != 0,
                },
            ))
        },
    )?;
    Ok(in_order(rows, |attachment| &attachment.id))
}

/// The share cards of a conversation's messages by message id, each in its order. A card of the vault
/// `own` also says whether the other vault still has access.
fn shares(
    q: &mut impl Query,
    own: &str,
    thread_id: Uuid,
) -> Result<HashMap<String, Vec<PeerShare>>> {
    let rows = q.query_map(
        "SELECT a.message_id, a.id, a.share_id, a.name, a.mime, COALESCE(a.size, 0), \
           m.sender_vault = ?2, \
           EXISTS (SELECT 1 FROM haex_file_share_grants g \
             WHERE g.share_id = a.share_id AND g.vault_pubkey = t.peer_vault), \
           EXISTS (SELECT 1 FROM haex_file_shares s WHERE s.id = a.share_id \
             AND s.served_at IS NOT s.changed_at) \
         FROM chat_attachments a \
         JOIN chat_peer_messages m ON m.id = a.message_id \
         JOIN chat_threads t ON t.id = m.thread_id \
         WHERE m.thread_id = ?1 AND a.kind = 'share' AND a.share_id IS NOT NULL",
        params![thread_id.to_string(), own],
        |row| {
            let (own, active, pending): (bool, bool, bool) =
                (row.get(6)?, row.get(7)?, row.get(8)?);
            Ok((
                row.get::<_, String>(0)?,
                PeerShare {
                    id: row.get(1)?,
                    share_id: row.get(2)?,
                    name: row.get(3)?,
                    mime: row.get(4)?,
                    size: row.get(5)?,
                    active: own.then_some(active),
                    ending: own && !active && pending,
                },
            ))
        },
    )?;
    Ok(in_order(rows, |share| &share.id))
}

/// The `rows` by message id, each message's in the order of the message.
fn in_order<T>(rows: Vec<(String, T)>, id_of: impl Fn(&T) -> &str) -> HashMap<String, Vec<T>> {
    let mut by_message: HashMap<String, Vec<T>> = HashMap::new();
    for (message_id, row) in rows {
        by_message.entry(message_id).or_default().push(row);
    }
    // The ids carry the index only inside their hash, so the order is the one of the message.
    for (message_id, found) in &mut by_message {
        let Ok(message) = Uuid::parse_str(message_id) else {
            continue;
        };
        let index_of = |id: &str| {
            (0..super::envelope::MAX_ATTACHMENTS)
                .find(|index| super::ids::attachment_id(message, *index).to_string() == id)
                .unwrap_or(usize::MAX)
        };
        found.sort_by_key(|row| index_of(id_of(row)));
    }
    by_message
}

/// The newest `sort_at` of a conversation, 0 without messages.
pub fn newest(q: &mut impl Query, thread_id: Uuid) -> Result<i64> {
    Ok(q.query_row(
        "SELECT COALESCE(MAX(sort_at), 0) FROM chat_peer_messages WHERE thread_id = ?1",
        params![thread_id.to_string()],
        |row| row.get::<_, i64>(0),
    )?
    .unwrap_or(0))
}
