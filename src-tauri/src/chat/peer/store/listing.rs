//! Reads the conversation list: the rows, the peer each direct conversation resolves to and the previews of the last message.

use super::super::messages::{self};
use super::super::settings;
use super::{request_card, Conversation, ConversationKind, ConversationState, ListFilter};
use crate::contacts::card::received;
use crate::error::{HaexError, Result};
use crate::storage::query::Query;
use crate::sync::presence::decode_hex;
use haex_crdt::rusqlite::{params, Row};
use uuid::Uuid;

/// How long the preview of the last message may be, in characters.
pub(super) const PREVIEW_CHARS: usize = 120;

/// How long the list's preview may be, in characters: room for two lines of the list.
pub(super) const LIST_PREVIEW_CHARS: usize = 160;

pub(super) struct Row0 {
    pub(super) id: String,
    pub(super) kind: ConversationKind,
    pub(super) state: ConversationState,
    pub(super) title: String,
    pub(super) peer_vault: Option<String>,
    pub(super) muted: bool,
    pub(super) unread: i64,
    pub(super) last_text: Option<String>,
    pub(super) last_at: i64,
    pub(super) peer_answered: bool,
    pub(super) blocked_by_peer: bool,
    pub(super) request_last_at: Option<i64>,
    pub(super) peer_blocked: bool,
}

/// Every conversation matching `filter`, newest activity first. `own_vault` is the vault identity
/// (hex) whose own messages never count as unread.
pub fn list(q: &mut impl Query, own_vault: &str, filter: ListFilter) -> Result<Vec<Conversation>> {
    let state_clause = if filter.requests {
        "t.state = 'request'"
    } else {
        "t.state <> 'request' AND (t.kind <> 'direct' OR t.state <> 'closed' OR EXISTS (\
           SELECT 1 FROM chat_peer_messages m WHERE m.thread_id = t.id\
         ))"
    };
    // A blocked vault's conversations, requests included, show nowhere but in their own list.
    let blocked_clause = if filter.blocked {
        "t.state <> 'request' AND t.kind = 'direct' AND t.peer_vault IN \
           (SELECT vault_pubkey FROM haex_contacts_blocked_vaults)"
    } else {
        "(t.peer_vault IS NULL OR t.peer_vault NOT IN \
           (SELECT vault_pubkey FROM haex_contacts_blocked_vaults))"
    };
    let state_clause = if filter.blocked { "1" } else { state_clause };
    let kind = filter.kind.map(ConversationKind::as_str);
    let show_read = settings::read_receipts(q)?;
    let sql = format!(
        "SELECT t.id, t.kind, t.state, t.title, t.peer_vault, t.muted, \
           (SELECT COUNT(*) FROM chat_peer_messages m \
              WHERE m.thread_id = t.id AND m.sort_at > COALESCE(t.last_read_at, 0) \
                AND m.sender_vault <> ?1), \
           (SELECT CASE WHEN EXISTS (SELECT 1 FROM chat_attachments a \
                WHERE a.message_id = m.id AND a.kind = 'share') \
              THEN substr(m.text, 1, instr(m.text || char(10), char(10)) - 1) \
              ELSE m.text END \
              FROM chat_peer_messages m WHERE m.thread_id = t.id \
              ORDER BY m.sort_at DESC, m.id DESC LIMIT 1), \
           CASE WHEN t.state = 'request' THEN COALESCE(t.request_last_at, t.updated_at) \
             ELSE MAX(t.updated_at, COALESCE((SELECT MAX(m.sort_at) FROM chat_peer_messages m \
               WHERE m.thread_id = t.id), 0)) END AS last_at, \
           (EXISTS (SELECT 1 FROM chat_peer_messages m \
              WHERE m.thread_id = t.id AND m.sender_vault = t.peer_vault) \
            OR EXISTS (SELECT 1 FROM chat_deliveries d \
              JOIN chat_peer_messages m ON m.id = d.message_id \
              WHERE m.thread_id = t.id AND d.delivered_at IS NOT NULL)), \
           t.peer_blocked_at IS NOT NULL, t.request_last_at, \
           t.peer_vault IN (SELECT vault_pubkey FROM haex_contacts_blocked_vaults) \
         FROM chat_threads t \
         WHERE {state_clause} AND {blocked_clause} AND (?2 IS NULL OR t.kind = ?2) \
         ORDER BY last_at DESC, t.id"
    );
    let rows = q.query_map(&sql, params![own_vault, kind], row0)?;
    rows.into_iter()
        .map(|row| resolve_peer(q, row, own_vault, show_read))
        .collect()
}

pub(super) fn row0(row: &Row<'_>) -> haex_crdt::rusqlite::Result<Row0> {
    let kind: String = row.get(1)?;
    let state: String = row.get(2)?;
    let last_text: Option<String> = row.get(7)?;
    Ok(Row0 {
        id: row.get(0)?,
        kind: ConversationKind::parse(&kind)?,
        state: ConversationState::parse(&state)?,
        title: row.get(3)?,
        peer_vault: row.get(4)?,
        muted: row.get::<_, i64>(5)? != 0,
        unread: row.get(6)?,
        last_text: last_text.map(|text| list_preview(&text)),
        last_at: row.get(8)?,
        peer_answered: row.get(9)?,
        blocked_by_peer: row.get(10)?,
        request_last_at: row.get(11)?,
        peer_blocked: row.get::<_, Option<bool>>(12)?.unwrap_or(false),
    })
}

pub(super) fn resolve_peer(
    q: &mut impl Query,
    row: Row0,
    own_vault: &str,
    show_read: bool,
) -> Result<Conversation> {
    let mut peer_contact_id = None;
    let mut peer_card_name = None;
    let mut peer_without_relays = false;
    if let Some(vault) = row.peer_vault.as_deref().and_then(vault_bytes) {
        if let Some((contact_id, card)) = received::stored(q, &vault)? {
            peer_contact_id = Some(contact_id);
            peer_card_name = Some(card.card.name);
            peer_without_relays = received::addresses(q, &vault)?.nostr_relays.is_empty();
        } else if row.state == ConversationState::Request {
            // A request shows the name on the card its sender carried (FR-040).
            let id = Uuid::parse_str(&row.id).map_err(|_| HaexError::InvalidInput {
                reason: "a conversation id is no UUID".into(),
            })?;
            peer_card_name = request_card(q, id)?.map(|card| card.card.name);
        }
    }
    let last_delivery = if row.kind == ConversationKind::Note {
        None
    } else {
        messages::last_delivery(q, own_vault, &row.id, show_read)?
    };
    Ok(Conversation {
        id: row.id,
        kind: row.kind,
        state: row.state,
        title: row.title,
        peer_vault: row.peer_vault,
        peer_contact_id,
        peer_card_name,
        peer_without_relays,
        muted: row.muted,
        unread: row.unread,
        last_text: row.last_text,
        last_delivery,
        last_at: row.last_at,
        peer_answered: row.peer_answered,
        blocked_by_peer: row.blocked_by_peer,
        request_last_at: row.request_last_at,
        peer_blocked: row.peer_blocked,
    })
}

pub(crate) fn preview(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    match line.char_indices().nth(PREVIEW_CHARS) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line.to_owned(),
    }
}

/// The start of a message for the list: its lines and blanks run together, cut after
/// [`LIST_PREVIEW_CHARS`] characters.
pub(super) fn list_preview(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(LIST_PREVIEW_CHARS) {
        Some((cut, _)) => format!("{}…", flat[..cut].trim_end()),
        None => flat,
    }
}

pub(super) fn vault_bytes(hex: &str) -> Option<[u8; 32]> {
    decode_hex(hex).ok()?.try_into().ok()
}
