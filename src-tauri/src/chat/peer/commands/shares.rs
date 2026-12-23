//! Large files of contact conversations (spec 125, contracts/ipc.md): they are not uploaded but shared
//! as a file share of spec 056. Sending shares the files and queues a message with a card for each;
//! using a card asks the sender's device.

use std::sync::Arc;

use haex_crdt::rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use ts_rs::TS;
use uuid::Uuid;

use super::messages::{session, uuid, SentMessage};
use crate::chat::peer::delivery::now_ms;
use crate::chat::peer::envelope::{FileShareRef, MAX_ATTACHMENTS};
use crate::chat::peer::send::{self, Content};
use crate::chat::peer::session::Me;
use crate::contacts::card::received as cards;
use crate::error::{HaexError, Result};
use crate::files::browser_commands::peer_links;
use crate::files::kind::mime_for;
use crate::files::peer::connect::{key_of, Connections};
use crate::files::peer::contacts::{self, Asked};
use crate::files::peer::store::{peer_access, PeerStore};
use crate::files::peer::wire::Caller;
use crate::files::share::grant::{self, LocalFile};
use crate::files::share::manage::may_receive;
use crate::files::share::received::{self, received_id};
use crate::files::share::SHARE_PREFIX;
use crate::files::state::FilesState;
use crate::files::storage_source::StorageFiles;
use crate::files::{local::OwnPlaces, EntryKind, FilesError, FilesErrorCode};
use crate::passwords::clock;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::query::Query;
use crate::sync::keys::hex;
use crate::vault_gate::VaultDb;
use crate::window_texts;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareFilesArgs {
    pub thread_id: String,
    /// Files of this device, by their paths.
    pub paths: Vec<String>,
    /// A UUID the window makes once per message; a retry with the same key sends nothing twice.
    pub idempotency_key: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveArgs {
    /// The card's id (`ChatPeerShare.id`).
    pub attachment_id: String,
}

/// Where the file of a share card is, or why it cannot be reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum ChatShareResolved {
    /// The file `path` of the received share `storage_id`.
    Ready { storage_id: String, path: String },
    /// The sender's device does not answer.
    Unreachable,
    /// The sender's device answered, but gives this vault the file no longer.
    NotShared,
    /// The sender is no contact any more, so its devices are not known.
    NoContact,
}

/// Shares files of this device with the vault of a direct conversation, for reading, and sends a
/// message with a card for each (FR-001 to FR-004).
#[tauri::command]
pub async fn chat_peer_share_files(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    args: ShareFilesArgs,
) -> Result<SentMessage> {
    let thread_id = uuid(&args.thread_id, "threadId")?;
    let event_id = uuid(&args.idempotency_key, "idempotencyKey")?
        .simple()
        .to_string();
    let session = session(&app)?;
    let db = active_database(&state)?;
    let locale = state.extensions().context().locale;
    let request = ShareFiles {
        thread_id,
        event_id,
        paths: args.paths,
        locale,
    };
    let message_id = share_files(&db, &session.me, &files.own, request, now_ms()).await?;
    session.kick.notify_one();
    Ok(SentMessage {
        message_id: message_id.to_string(),
    })
}

/// Asks the sender's device for the file of a share card; only when the person uses the card
/// (FR-008).
#[tauri::command]
pub async fn chat_share_resolve(
    app: AppHandle,
    state: State<'_, AppState>,
    args: ResolveArgs,
) -> Result<ChatShareResolved> {
    let id = uuid(&args.attachment_id, "attachmentId")?;
    state.ensure_not_published_test_vault()?;
    let db = active_database(&state)?;
    // Without the links of the sync session no other device is reachable.
    match peer_links(&app) {
        Ok(links) => resolve(&db, links, id).await,
        Err(_) => Ok(ChatShareResolved::Unreachable),
    }
}

/// What [`share_files`] shares and with whom.
struct ShareFiles {
    thread_id: Uuid,
    event_id: String,
    paths: Vec<String>,
    /// The language of the text for versions that do not know share cards.
    locale: String,
}

fn refused(reason: &str) -> HaexError {
    HaexError::InvalidInput {
        reason: reason.to_owned(),
    }
}

/// Why a file cannot be shared, as a text key of the window.
fn unshareable(error: FilesError) -> HaexError {
    refused(match error.code {
        FilesErrorCode::HaexOwned => "chat.share.ownData",
        FilesErrorCode::InvalidPath => "chat.share.notAFile",
        _ => "chat.file.unreadable",
    })
}

/// The grants and the message are one transaction: no card without access, and no access without
/// the card that names it (FR-004).
async fn share_files(
    db: &VaultDb,
    me: &Me,
    own: &OwnPlaces,
    request: ShareFiles,
    now: i64,
) -> Result<Uuid> {
    let ShareFiles {
        thread_id,
        event_id,
        paths,
        locale,
    } = request;
    if paths.is_empty() || paths.len() > MAX_ATTACHMENTS {
        return Err(refused("chat.share.tooMany"));
    }
    // A retry answers the first message, also when a file is gone by now.
    let (asker, event) = (me.clone(), event_id.clone());
    let sent = db
        .read(move |q| Ok(send::sent_already(q, &asker, thread_id, &event)?))
        .await?;
    if let Some(message_id) = sent {
        return Ok(message_id);
    }
    let own = own.clone();
    let files = tokio::task::spawn_blocking(move || {
        let mut files: Vec<LocalFile> = Vec::new();
        for path in &paths {
            let file = grant::local_file(&own, path)?;
            if !files.iter().any(|known| known.path == file.path) {
                files.push(file);
            }
        }
        Ok::<_, FilesError>(files)
    })
    .await
    .map_err(|error| refused(&error.to_string()))?
    .map_err(unshareable)?;
    let me = me.clone();
    db.write(move |tx| {
        // Again under the write lock: a call with the same key may have come first, and this one must
        // not leave access to files its message does not name.
        if let Some(message_id) = send::sent_already(tx, &me, thread_id, &event_id)? {
            return Ok(message_id);
        }
        let peer = send::direct_recipient(tx, thread_id)?;
        if !may_receive(tx, &peer)? {
            return Err(refused("chat.share.noCard").into());
        }
        let shared_at = clock::now();
        let mut file_shares = Vec::with_capacity(files.len());
        for file in &files {
            let share = grant::add_reader(tx, &me.device_uuid, file, &peer, &shared_at)?;
            let card = FileShareRef {
                share,
                device: hex(&me.keys.endpoint_id),
                name: file.name.clone(),
                mime: mime_for(&file.name)
                    .unwrap_or("application/octet-stream")
                    .to_owned(),
                size: file.size,
            };
            if !card.is_valid() {
                return Err(refused("chat.file.unreadable").into());
            }
            file_shares.push(card);
        }
        let content = Content {
            text: &fallback_text(&locale, &files),
            attachments: Vec::new(),
            file_shares,
        };
        Ok(send::queue(tx, &me, thread_id, &event_id, content, now)?)
    })
    .await
}

/// The text of the message for versions that do not know share cards (FR-011). Its first line also
/// stands for the message in the conversation list and in a notification.
fn fallback_text(locale: &str, files: &[LocalFile]) -> String {
    let names: Vec<String> = files
        .iter()
        .map(|file| format!("{} ({})", file.name, size_text(locale, file.size)))
        .collect();
    format!(
        "{}\n{}",
        window_texts::text(
            locale,
            "chat.share.message",
            &[("files", &names.join(", "))]
        ),
        window_texts::text(locale, "chat.share.needsUpdate", &[])
    )
}

/// `size` in GB or MB with one decimal, as the window's language writes it.
fn size_text(locale: &str, size: u64) -> String {
    const MB: u64 = 1024 * 1024;
    let (unit, name) = if size >= 1024 * MB {
        (1024 * MB, "GB")
    } else {
        (MB, "MB")
    };
    let tenths = u128::from(size) * 10 / u128::from(unit);
    let point = if locale.starts_with("de") { ',' } else { '.' };
    format!("{}{point}{} {name}", tenths / 10, tenths % 10)
}

/// The share a card names, and the vault that sent it: the sender of the message, never something
/// the card says (FR-007).
struct Card {
    share: String,
    device: String,
    vault: String,
    /// The contact that holds the sender's card; `None` when there is none or it is blocked.
    contact: Option<String>,
}

async fn resolve(
    db: &VaultDb,
    links: Arc<Connections>,
    attachment_id: Uuid,
) -> Result<ChatShareResolved> {
    let card = db
        .read(move |q| {
            let row: Option<(String, String, String)> = q.query_row(
                "SELECT a.share_id, a.share_device, m.sender_vault FROM chat_attachments a \
                 JOIN chat_peer_messages m ON m.id = a.message_id \
                 WHERE a.id = ?1 AND a.kind = 'share'",
                params![attachment_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            let Some((share, device, vault)) = row else {
                return Ok(None);
            };
            let contact = match key_of(&vault) {
                Some(key) if !cards::is_blocked(q, &key)? => {
                    cards::stored(q, &key)?.map(|(contact, _)| contact)
                }
                _ => None,
            };
            Ok(Some(Card {
                share,
                device,
                vault,
                contact,
            }))
        })
        .await?
        .ok_or_else(|| HaexError::NotFound {
            name: "share card".into(),
        })?;
    let Some(contact) = card.contact else {
        return Ok(ChatShareResolved::NoContact);
    };
    let ask = || contacts::query_device(db, &links, &contact, &card.device);
    let failed = |error: FilesError| refused(&error.message);
    let mut asked = ask().await.map_err(failed)?;
    if asked == Asked::Refused {
        // A connection that broke during the handshake looks like a refusal.
        asked = ask().await.map_err(failed)?;
    }
    match asked {
        Asked::Answered => {}
        Asked::Refused => return Ok(ChatShareResolved::NotShared),
        Asked::Unreached => return Ok(ChatShareResolved::Unreachable),
    }
    let id = received_id(&card.vault, &card.share);
    let known = id.clone();
    let given = db
        .read(move |q| Ok(received::get(q, &known)?.is_some()))
        .await?;
    if !given {
        return Ok(ChatShareResolved::NotShared);
    }
    let storage_id = format!("{SHARE_PREFIX}{id}");
    let access = peer_access(&storage_id, Some(&card.share));
    let files = StorageFiles::new(Arc::new(PeerStore::new(links, Caller::User)), access);
    // The root of a shared file lists exactly this file; the card's name is only the sender's word.
    Ok(match files.list("/").await {
        Ok(entries) => entries
            .into_iter()
            .find(|entry| entry.kind == EntryKind::File)
            .map_or(ChatShareResolved::NotShared, |entry| {
                ChatShareResolved::Ready {
                    storage_id,
                    path: entry.path,
                }
            }),
        Err(error)
            if matches!(
                error.code,
                FilesErrorCode::NoAccess | FilesErrorCode::NotFound
            ) =>
        {
            ChatShareResolved::NotShared
        }
        Err(_) => ChatShareResolved::Unreachable,
    })
}

#[cfg(test)]
#[path = "shares_tests.rs"]
mod tests;
