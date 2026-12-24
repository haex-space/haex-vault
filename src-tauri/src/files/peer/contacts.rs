//! A contact's shares in the file browser (spec 056 US2, FR-028–FR-031): asking every device on the
//! contact's stored card at once, writing each answer as it comes, and the contacts with what is
//! known of their shares for the sidebar. Only a person's action asks (expanding a contact).

use std::time::Duration;

use futures::future::join_all;
use serde::Serialize;
use ts_rs::TS;

use super::connect::Connections;
use super::wire::{Caller, Op, Reply, WireShare};
use crate::contacts::card::format::{CardDevice, SignedCard};
use crate::contacts::card::received as cards;
use crate::files::share::received::{self, Answerer, ReceivedShare};
use crate::files::share::{FileShareItemKind, FileShareLevel, SHARE_PREFIX};
use crate::files::{FilesError, FilesErrorCode};
use crate::passwords::clock;
use crate::remote_storage::StorageError;
use crate::sync::keys::hex;
use crate::sync::presence::endpoint_addr_of;
use crate::vault_gate::VaultDb;
use crate::HaexError;

/// How long a contact's devices get to answer (FR-008: then "nicht erreichbar").
pub const ANSWER_LIMIT: Duration = Duration::from_secs(10);

/// A share a contact gave this vault, for the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct FilesReceivedShare {
    /// The storage id `share:<id>`.
    pub storage_id: String,
    /// The endpoint id of the serving device as hex, which its connections are listed by (spec 106).
    pub endpoint_id: String,
    pub name: String,
    pub item_kind: FileShareItemKind,
    pub level: FileShareLevel,
    /// Whether its device answered this session.
    pub reachable: bool,
}

/// A contact with a stored card and the shares it gave this vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct FilesContactShares {
    pub contact_id: String,
    /// The name the card carries.
    pub contact_name: String,
    pub vault_pubkey: String,
    pub shares: Vec<FilesReceivedShare>,
}

fn failed(error: crate::error::HaexError) -> FilesError {
    log::warn!("files: the shares of a contact could not be read: {error}");
    FilesError::new(
        FilesErrorCode::Unsupported,
        "the contact's shares could not be read",
    )
}

fn view(
    contact_id: String,
    card: &SignedCard,
    contact_name: String,
    rows: Vec<ReceivedShare>,
    links: Option<&Connections>,
) -> FilesContactShares {
    FilesContactShares {
        contact_id,
        contact_name,
        vault_pubkey: hex(&card.card.vault),
        shares: rows
            .into_iter()
            .map(|row| FilesReceivedShare {
                reachable: links.is_some_and(|links| links.reaches(&row.owner_endpoint_id)),
                storage_id: format!("{SHARE_PREFIX}{}", row.id),
                endpoint_id: row.owner_endpoint_id,
                name: row.name,
                item_kind: row.item_kind,
                level: row.level,
            })
            .collect(),
    }
}

/// Every contact with a stored card that is not blocked, with the shares known of it (FR-031).
pub async fn known(
    db: &VaultDb,
    links: Option<&Connections>,
) -> Result<Vec<FilesContactShares>, FilesError> {
    let found = db
        .read(|q| {
            let mut found = Vec::new();
            for contact_id in cards::with_cards(q)? {
                let Some(card) = cards::stored_of_contact(q, &contact_id)? else {
                    continue;
                };
                if cards::is_blocked(q, &card.card.vault)? {
                    continue;
                }
                let rows = received::of_vault(q, &hex(&card.card.vault))?;
                let contact_name = match crate::contacts::store::load(q, &contact_id) {
                    Ok(contact) => contact.name,
                    Err(HaexError::ContactsNotFound) => continue,
                    Err(error) => return Err(error.into()),
                };
                found.push((contact_id, card, contact_name, rows));
            }
            Ok(found)
        })
        .await
        .map_err(failed)?;
    let mut contacts: Vec<FilesContactShares> = found
        .into_iter()
        .map(|(contact_id, card, contact_name, rows)| {
            view(contact_id, &card, contact_name, rows, links)
        })
        .collect();
    contacts.sort_by_cached_key(|contact| contact.contact_name.to_lowercase());
    Ok(contacts)
}

/// Asks every device on `contact_id`'s card for its shares, writes each answer (FR-030) and returns
/// what is known afterwards; a device that does not answer keeps its shares, unreachable.
pub async fn query(
    db: &VaultDb,
    links: &Connections,
    contact_id: String,
) -> Result<FilesContactShares, FilesError> {
    let (card, _, contact_name) = ask(db, links, &contact_id, None).await?;
    let owner = hex(&card.card.vault);
    let rows = db
        .read(move |q| Ok(received::of_vault(q, &owner)?))
        .await
        .map_err(failed)?;
    Ok(view(contact_id, &card, contact_name, rows, Some(links)))
}

/// How a contact's device took the question for its shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Answered,
    /// It ended the connection without a reason, as it does when it serves this vault nothing
    /// (FR-009). A connection that breaks during the handshake looks the same.
    Refused,
    Unreached,
}

/// [`query`] for one device of the contact, by its endpoint id; `Unreached` also when no stored
/// card names it.
pub async fn query_device(
    db: &VaultDb,
    links: &Connections,
    contact_id: &str,
    endpoint: &str,
) -> Result<Asked, FilesError> {
    let (_, asked, _) = ask(db, links, contact_id, Some(endpoint)).await?;
    Ok(asked.first().copied().unwrap_or(Asked::Unreached))
}

/// Asks the devices on `contact_id`'s cards, or only the one at the endpoint `only`, and writes what
/// they answer.
async fn ask(
    db: &VaultDb,
    links: &Connections,
    contact_id: &str,
    only: Option<&str>,
) -> Result<(SignedCard, Vec<Asked>, String), FilesError> {
    let id = contact_id.to_owned();
    let (card, addresses, contact_name) = db
        .read(move |q| {
            let Some(card) = cards::stored_of_contact(q, &id)? else {
                return Ok(None);
            };
            if cards::is_blocked(q, &card.card.vault)? {
                return Ok(None);
            }
            // The devices of all stored cards of the vault, not of one (spec 060).
            let addresses = cards::addresses(q, &card.card.vault)?;
            let contact_name = match crate::contacts::store::load(q, &id) {
                Ok(contact) => contact.name,
                Err(HaexError::ContactsNotFound) => return Ok(None),
                Err(error) => return Err(error.into()),
            };
            Ok(Some((card, addresses, contact_name)))
        })
        .await
        .map_err(failed)?
        .ok_or_else(|| FilesError::new(FilesErrorCode::NotFound, "no stored card"))?;
    let vault = card.card.vault;
    let devices = addresses
        .devices
        .iter()
        .filter(|device| only.is_none_or(|only| hex(&device.endpoint_id) == only));
    let asks = devices.map(|device| async move {
        let asked = tokio::time::timeout(ANSWER_LIMIT, ask_one(links, vault, device)).await;
        (device, asked.unwrap_or(Err(Asked::Unreached)))
    });
    let mut outcomes = Vec::new();
    let mut answers = Vec::new();
    for (device, asked) in join_all(asks).await {
        match asked {
            Ok(shares) => {
                outcomes.push(Asked::Answered);
                answers.push((hex(&device.device_pubkey), hex(&device.endpoint_id), shares));
            }
            Err(outcome) => outcomes.push(outcome),
        }
    }
    let owner = hex(&vault);
    db.write(move |tx| {
        let now = clock::now();
        for (device, endpoint, shares) in &answers {
            let from = Answerer {
                vault: &owner,
                device,
                endpoint,
            };
            received::apply_answer(tx, from, shares, &now)?;
        }
        Ok(())
    })
    .await
    .map_err(failed)?;
    Ok((card, outcomes, contact_name))
}

/// The shares `device` of `vault` gives this vault, or how it did not answer.
async fn ask_one(
    links: &Connections,
    vault: [u8; 32],
    device: &CardDevice,
) -> Result<Vec<WireShare>, Asked> {
    let addr = endpoint_addr_of(&device.endpoint_id, device.iroh_relay.as_deref(), &[])
        .map_err(|_| Asked::Unreached)?;
    let link = links
        .link_to_contact(vault, addr)
        .await
        .map_err(|error| match error {
            StorageError::MissingRight => Asked::Refused,
            _ => Asked::Unreached,
        })?;
    match link.ask(Caller::User, Op::Shares).await {
        Ok((Reply::Shares(shares), _)) => Ok(shares),
        _ => Err(Asked::Unreached),
    }
}

/// The id at its owner of the received share `storage_id`, which its requests name.
pub async fn share_of(db: &VaultDb, storage_id: &str) -> Result<String, FilesError> {
    let id = storage_id
        .strip_prefix(SHARE_PREFIX)
        .ok_or_else(|| FilesError::new(FilesErrorCode::NotFound, "not a received share"))?
        .to_owned();
    db.read(move |q| Ok(received::get(q, &id)?))
        .await
        .map_err(failed)?
        .map(|row| row.share_id)
        .ok_or_else(|| FilesError::new(FilesErrorCode::NotFound, "no such share"))
}
