//! A verified rumor becomes rows (spec 072 research R4, R6): a message lands on the row its derived
//! id names, whichever way it arrived first (a wrap to this device, one to another own device, the
//! own-device sync), and a receipt sets the delivery states of the own messages once.

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use super::envelope::{self, Attachment, Body, Envelope, FileShareRef, Receipt, To};
use super::session::Me;
use super::verify::vault_bytes;
use super::{ids, store};
use crate::contacts::card::{format, received};
use crate::error::Result;
use crate::sync::presence::decode_hex;

/// How far a sender's clock may run ahead before the arrival time orders the message (R4).
pub const CLOCK_SLACK_MS: i64 = 5 * 60 * 1000;

/// A message this device stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub thread_id: Uuid,
    pub message_id: Uuid,
    /// The other vault of the direct conversation, hex.
    pub peer: String,
    /// `false` when the row was there already.
    pub new: bool,
    /// The message came from the other vault (not from an own other device).
    pub incoming: bool,
    /// The message has attachments for this device to download.
    pub attachments: bool,
    /// A stranger knocked (spec 099 FR-002): nothing of the message was stored, only its request;
    /// `new` says whether the request is new (FR-004). No receipt goes back (FR-005).
    pub knock: bool,
}

/// Who receives: the own vault (hex) and this device's `vault_device_uuid`.
#[derive(Debug, Clone, Copy)]
pub struct Receiver<'a> {
    pub vault: &'a str,
    pub device_uuid: &'a str,
}

/// Stores a verified message of `sender_device` (hex) in its direct conversation, opened when
/// there is none yet. An own message from another own device also gets its delivery row, so the
/// receipts that reach this device find it. A note of another own device lands in the notes and
/// gets no delivery row (FR-002b). A message of a stranger (no stored card) stores nothing but its
/// request (spec 099 FR-001, FR-002, research R1). `None` for an unsupported envelope or a stranger
/// whose card does not parse.
pub fn message(
    tx: &mut CrdtTransaction<'_>,
    me: Receiver<'_>,
    sender_device: &str,
    envelope: &Envelope,
    now: i64,
) -> Result<Option<Stored>> {
    let (thread_id, peer, incoming, note) = match &envelope.to {
        To::Direct(to) => {
            let incoming = envelope.from != me.vault;
            let peer = if incoming { &envelope.from } else { to };
            (
                store::open_direct(tx, me.vault, peer, now)?,
                peer,
                incoming,
                false,
            )
        }
        // Verified for the own vault from an own device; a note of anybody else is no note.
        To::Note(vault) if *vault == me.vault && envelope.from == me.vault => (
            store::open_note(tx, me.vault, now)?,
            &envelope.from,
            false,
            true,
        ),
        To::Note(_) | To::Group(_) => return Ok(None),
    };
    if incoming {
        match gate(tx, me.vault, envelope, now)? {
            Gate::Contact => {}
            Gate::Knock { thread_id, first } => {
                return Ok(Some(Stored {
                    thread_id,
                    message_id: ids::message_id(thread_id, &envelope.from, &envelope.id),
                    peer: peer.clone(),
                    new: first,
                    incoming: true,
                    attachments: false,
                    knock: true,
                }));
            }
            Gate::Nothing => return Ok(None),
        }
    }
    let message_id = ids::message_id(thread_id, &envelope.from, &envelope.id);
    let mut stored = Stored {
        thread_id,
        message_id,
        peer: peer.clone(),
        new: false,
        incoming,
        attachments: false,
        knock: false,
    };
    let present: Option<i64> = tx.query_row(
        "SELECT 1 FROM chat_peer_messages WHERE id = ?1",
        params![message_id.to_string()],
        |row| row.get(0),
    )?;
    if present.is_some() {
        return Ok(Some(stored));
    }
    let Body::Message(body) = &envelope.body;
    stored.attachments = !body.attachments.is_empty();
    insert_message(
        tx,
        &MessageRow {
            id: message_id,
            thread_id,
            event_id: &envelope.id,
            sender_vault: &envelope.from,
            sender_device,
            text: &body.text,
            sent_at: envelope.at,
            received_at: now,
            inserted_by: me.device_uuid,
        },
    )?;
    insert_attachments(tx, message_id, &body.attachments)?;
    insert_shares(tx, message_id, body.attachments.len(), &body.file_shares)?;
    if !incoming && !note {
        ensure_delivery(tx, message_id, peer)?;
    }
    stored.new = true;
    Ok(Some(stored))
}

/// What the gate makes of an incoming message (spec 099 research R1).
enum Gate {
    /// Its vault is a contact: the message is stored.
    Contact,
    /// A stranger: only its request is kept; `first` when the conversation became a request now.
    Knock { thread_id: Uuid, first: bool },
    /// Nothing is kept.
    Nothing,
}

/// A message of a contact is stored, and ends a request of its vault that is still open on this
/// device (its card arrived through the sync before the conversation did). A message of a vault
/// without a stored card leaves its request with the carried card and nothing else (spec 099
/// FR-002, FR-003). Blocked vaults do not get here (`verify::check_peer`).
fn gate(tx: &mut CrdtTransaction<'_>, own: &str, envelope: &Envelope, now: i64) -> Result<Gate> {
    let Some(from) = vault_bytes(&envelope.from) else {
        return Ok(Gate::Nothing);
    };
    if received::stored(tx, &from)?.is_some() {
        store::accept_requests_of(tx, &envelope.from)?;
        return Ok(Gate::Contact);
    }
    // The receiver checks parsed this card already; one that does not parse leaves nothing.
    let Ok(card) = format::parse(&envelope.card) else {
        return Ok(Gate::Nothing);
    };
    let thread_id = store::open_direct(tx, own, &envelope.from, now)?;
    let first = store::mark_request(tx, thread_id, &envelope.from, &card, now)?;
    Ok(Gate::Knock { thread_id, first })
}

/// The columns of a new message row.
pub struct MessageRow<'a> {
    pub id: Uuid,
    pub thread_id: Uuid,
    pub event_id: &'a str,
    pub sender_vault: &'a str,
    pub sender_device: &'a str,
    pub text: &'a str,
    pub sent_at: i64,
    pub received_at: i64,
    pub inserted_by: &'a str,
}

/// Inserts a text message; `sort_at` follows research R4.
pub fn insert_message(tx: &mut CrdtTransaction<'_>, row: &MessageRow<'_>) -> Result<()> {
    let sort_at = row.sent_at.min(row.received_at + CLOCK_SLACK_MS);
    tx.execute(
        "INSERT INTO chat_peer_messages (id, thread_id, event_id, sender_vault, sender_device, \
           kind, text, sent_at, received_at, sort_at, inserted_by) \
         VALUES (?1, ?2, ?3, ?4, ?5, 'text', ?6, ?7, ?8, ?9, ?10)",
        params![
            row.id.to_string(),
            row.thread_id.to_string(),
            row.event_id,
            row.sender_vault,
            row.sender_device,
            row.text,
            row.sent_at,
            row.received_at,
            sort_at,
            row.inserted_by
        ],
    )?;
    Ok(())
}

/// The rows of a message's attachments; their ids follow from the message id and the index, so
/// every device writes the same rows (research R4). The message-file marker counts only for the
/// sole attachment of a message: the attachments it carries take the indexes after it.
pub fn insert_attachments(
    tx: &mut CrdtTransaction<'_>,
    message_id: Uuid,
    attachments: &[Attachment],
) -> Result<()> {
    let sole = attachments.len() == 1;
    insert_rows(tx, message_id, 0, attachments, sole)
}

/// The rows of the attachments a message file carried (research R2 as amended 2026-12-23), from
/// index 1 after the file itself. A row that is there already (the sender wrote it, and the sync of
/// the own vault brought it) stays.
pub fn insert_carried(
    tx: &mut CrdtTransaction<'_>,
    message_id: Uuid,
    attachments: &[Attachment],
) -> Result<()> {
    insert_rows(tx, message_id, 1, attachments, false)
}

fn insert_rows(
    tx: &mut CrdtTransaction<'_>,
    message_id: Uuid,
    first: usize,
    attachments: &[Attachment],
    may_be_message_file: bool,
) -> Result<()> {
    for (offset, attachment) in attachments.iter().enumerate() {
        let Attachment::File(file) = attachment;
        let id = ids::attachment_id(message_id, first + offset).to_string();
        let present: Option<i64> = tx.query_row(
            "SELECT 1 FROM chat_attachments WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )?;
        if present.is_some() {
            continue;
        }
        let key = decode_hex(&file.blossom.key)
            .ok()
            .filter(|key| key.len() == 32);
        // The marker is the sender's word: it counts only for a message file of a size we read.
        let inline = may_be_message_file
            && file.inline
            && file.mime == envelope::MESSAGE_MIME
            && file.size <= envelope::MAX_MESSAGE_FILE_BYTES;
        tx.execute(
            "INSERT INTO chat_attachments (id, message_id, kind, name, mime, size, sha256, \
               blossom_url, blob_sha256, blob_key, inline) \
             VALUES (?1, ?2, 'file', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                message_id.to_string(),
                file.name,
                file.mime,
                i64::try_from(file.size).unwrap_or(i64::MAX),
                file.sha256.to_ascii_lowercase(),
                file.blossom.url,
                file.blossom.sha256.to_ascii_lowercase(),
                key,
                i64::from(inline)
            ],
        )?;
    }
    Ok(())
}

/// The rows of a message's share cards (spec 125); their ids go on counting after its `files` files.
pub fn insert_shares(
    tx: &mut CrdtTransaction<'_>,
    message_id: Uuid,
    files: usize,
    shares: &[FileShareRef],
) -> Result<()> {
    for (index, share) in shares.iter().enumerate() {
        tx.execute(
            "INSERT INTO chat_attachments (id, message_id, kind, name, mime, size, share_id, \
               share_device) \
             VALUES (?1, ?2, 'share', ?3, ?4, ?5, ?6, ?7)",
            params![
                ids::attachment_id(message_id, files + index).to_string(),
                message_id.to_string(),
                share.name,
                share.mime,
                i64::try_from(share.size).unwrap_or(i64::MAX),
                share.share,
                share.device
            ],
        )?;
    }
    Ok(())
}

/// The delivery row of an own message to `recipient`, created when missing.
pub fn ensure_delivery(
    tx: &mut CrdtTransaction<'_>,
    message_id: Uuid,
    recipient: &str,
) -> Result<()> {
    let id = ids::delivery_id(message_id, recipient).to_string();
    let present: Option<i64> = tx.query_row(
        "SELECT 1 FROM chat_deliveries WHERE id = ?1",
        params![id],
        |row| row.get(0),
    )?;
    if present.is_none() {
        tx.execute(
            "INSERT INTO chat_deliveries (id, message_id, recipient_vault) VALUES (?1, ?2, ?3)",
            params![id, message_id.to_string(), recipient],
        )?;
    }
    Ok(())
}

/// Applies a verified receipt of `receipt.from` to the own messages it names: `delivered_at`, and
/// for read ones also `read_at`, each set once; their outbox rows no longer await that vault (spec
/// 095). An answer it carries goes to [`super::gate::apply_received`]. Answers how many states
/// changed.
pub fn receipt(
    tx: &mut CrdtTransaction<'_>,
    me: &Me,
    receipt: &Receipt,
    sender_device: &str,
    now: i64,
) -> Result<usize> {
    let To::Direct(_) = receipt.thread else {
        return Ok(0);
    };
    // An answer of the other vault to this one (spec 099): parks or resumes what waits for it.
    let own = &me.vault_hex;
    super::gate::apply_received(tx, me, receipt, sender_device, now)?;
    let thread_id = ids::direct_thread_id(own, &receipt.from);
    let mut changed = 0;
    let read = receipt.read.iter().map(|id| (id, true));
    for (event_id, is_read) in receipt.delivered.iter().map(|id| (id, false)).chain(read) {
        let message_id = ids::message_id(thread_id, own, event_id);
        super::outbox::delivered(tx, &message_id.to_string(), &receipt.from)?;
        let delivery = ids::delivery_id(message_id, &receipt.from).to_string();
        let columns: &[&str] = if is_read {
            &["delivered_at", "read_at"]
        } else {
            &["delivered_at"]
        };
        for column in columns {
            changed += tx.execute(
                &format!(
                    "UPDATE chat_deliveries SET {column} = ?2 WHERE id = ?1 AND {column} IS NULL"
                ),
                params![delivery, now],
            )?;
        }
    }
    Ok(changed)
}

#[cfg(test)]
#[path = "receive_tests.rs"]
mod tests;
