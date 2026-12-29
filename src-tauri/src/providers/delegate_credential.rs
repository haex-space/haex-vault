//! The credential of a CLI delegate as an owned entry of the password manager (spec 096 FR-006,
//! research §10, `data-model.md` §3).
//!
//! The entry belongs to the haex-vault function `delegate`, so rule Z14 of spec 034 hides it from
//! every caller but the user and this module (the built-in agent never sees it). The secret is the
//! entry's password field; custom fields say what it is (`kind`, which the adapter turns into an
//! environment variable after containment), which account it serves (`account`: the provider id,
//! spec 128) and `device`: [`VAULT_SCOPE`] for the first account, the provider id for a further
//! one, which keeps an older version of the app from reading or replacing it. Entries are found by
//! their tag (`haex-delegate-<vendor>`); no row of the vault names an entry, so none can point at
//! the wrong one.
//!
//! An entry without `account` was saved before spec 128. Only one row may use it: the one with the
//! smallest id among the rows with an empty marker, which is the row an older version keeps.
//!
//! Concurrent saves can leave two entries of one account after a sync: the newest by `updated_at`
//! wins and the next save removes the older ones. An entry that cannot be found reads as
//! [`Read::Missing`]: it was deleted, or the sync has not brought it here yet, and an entry has no
//! id the caller could name to tell the two apart, so the message for that case says both.

use std::fmt;

use uuid::Uuid;
use zeroize::Zeroizing;

use crate::cli_tools::catalog::Catalog;
use crate::error::{HaexError, Result};
use crate::passwords::access::{Caller, Grant, GrantAction, Scope};
use crate::passwords::ids;
use crate::passwords::model::{ItemInput, KeyValueInput, SecretItem};
use crate::passwords::service::{Headers, PasswordsService};
use crate::storage::providers::{self as providers, ProviderKind};
use crate::vault_gate::VaultDb;

/// The haex-vault function that owns the entries (`haex_passwords_item_details.owner`) and the name
/// the delete warning of the password manager shows.
pub const FEATURE: &str = "delegate";

/// The caller this module reads and writes the password manager as.
pub const CALLER: Caller = Caller::Internal { feature: FEATURE };

/// The `device` value of the entry an older version of the app reads as the vendor's credential.
pub const VAULT_SCOPE: &str = "vault";

/// The `kind` of the device code the Abacus sign-in returns.
pub const KIND_DEVICE_CODE: &str = "device_code";

/// The custom field that names what the secret is.
const KIND_FIELD: &str = "kind";

/// The custom field that older versions select entries by.
const SCOPE_FIELD: &str = "device";

/// The custom field that names the account (the provider id).
const ACCOUNT_FIELD: &str = "account";

/// The marker in the row of an account signed in since spec 128. An empty marker is from before.
pub const OWN_MARKER: &[u8] = b"own";

/// Whether the credential of `vendor` lives in the password manager. Claude Code and Codex still
/// keep theirs in the provider row (spec 096 plan D9); Abacus is the first that does not.
pub fn lives_in_password_manager(vendor: &str) -> bool {
    vendor == "abacusai"
}

/// The tag of the entries of `vendor`; the one place of its name.
pub fn tag_of(vendor: &str) -> String {
    format!("haex-delegate-{vendor}")
}

/// The fixed grant of this module.
fn grants() -> [Grant; 1] {
    [Grant::new(GrantAction::ReadWrite, Scope::All)]
}

/// A credential as read: what it is and its secret. `Debug` prints no value.
pub struct Credential {
    kind: String,
    secret: Zeroizing<String>,
}

impl Credential {
    /// What the secret is (`device_code`).
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// The secret, for the one place that hands it to a process.
    pub fn secret(&self) -> &str {
        &self.secret
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credential")
            .field("kind", &self.kind)
            .field("secret", &"<redacted>")
            .finish()
    }
}

/// What a vendor's credential comes to when it is looked up.
#[derive(Debug)]
pub enum Read {
    Ready(Credential),
    /// No entry of this account: it was deleted, or has not arrived through the sync yet.
    Missing,
}

/// The value of the custom field `key` of `item`.
fn field<'a>(item: &'a SecretItem, key: &str) -> Option<&'a str> {
    item.key_values
        .iter()
        .find(|pair| pair.key.as_deref() == Some(key))
        .and_then(|pair| pair.value.as_deref())
}

/// Every readable entry of `vendor`'s tag, newest first.
async fn entries(passwords: &PasswordsService, vendor: &str) -> Result<Vec<SecretItem>> {
    let tag = ids::fold(&tag_of(vendor));
    let Headers::Items(headers) = passwords.list_headers(&CALLER, &grants()).await? else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for header in headers
        .into_iter()
        .filter(|header| header.tags.iter().any(|t| ids::fold(&t.name) == tag))
    {
        match passwords
            .read_secret_item(&CALLER, &grants(), header.id)
            .await
        {
            Ok(item) => found.push(item),
            // Deleted between the list and the read.
            Err(HaexError::PasswordsNotFound) => {}
            Err(error) => return Err(error),
        }
    }
    found.sort_by(|a, b| (&b.updated_at, &b.id).cmp(&(&a.updated_at, &a.id)));
    Ok(found)
}

/// Whether `item` is a credential of `account`; `legacy` lets it have an entry without one.
fn belongs(item: &SecretItem, account: &str, legacy: bool) -> bool {
    match field(item, ACCOUNT_FIELD).filter(|value| !value.is_empty()) {
        Some(named) => named == account,
        None => legacy && field(item, SCOPE_FIELD) == Some(VAULT_SCOPE),
    }
}

/// Whether the row `account` may use an entry that names no account: it is the only row of
/// `vendor` with an empty marker. With several, nobody can say whose the entry is, so none uses it.
/// Ask before the row is changed.
pub async fn may_use_legacy(db: &VaultDb, vendor: &str, account: Uuid) -> Result<bool> {
    let vendor = vendor.to_owned();
    let rows = db.read(move |r| providers::list_providers(r)).await?;
    let mut unmarked = rows.iter().filter(|row| {
        row.kind == ProviderKind::CliDelegate
            && row.adapter.as_deref() == Some(vendor.as_str())
            && row.credentials.as_deref().is_some_and(<[u8]>::is_empty)
    });
    Ok(unmarked.next().is_some_and(|row| row.id == account) && unmarked.next().is_none())
}

/// Saves the credential of `account`: a new entry first, then its older entries are removed, so
/// there is never a moment without a credential. `legacy` is [`may_use_legacy`] from before the
/// row of this sign-in was written.
pub async fn save(
    db: &VaultDb,
    vendor: &str,
    kind: &str,
    secret: &str,
    account: Uuid,
    legacy: bool,
) -> Result<()> {
    if kind.is_empty() || secret.is_empty() {
        return Err(HaexError::InvalidInput {
            reason: "delegate credential".to_owned(),
        });
    }
    let account = account.to_string();
    let passwords = PasswordsService::new(db.clone());
    let (earlier, others): (Vec<_>, Vec<_>) = entries(&passwords, vendor)
        .await?
        .into_iter()
        .partition(|item| belongs(item, &account, legacy));
    // The entry keeps the `device` value it had. A new one is the vendor's vault-wide entry only
    // while no other account holds that.
    let scope = earlier
        .iter()
        .find_map(|item| field(item, SCOPE_FIELD).filter(|value| !value.is_empty()))
        .unwrap_or_else(|| {
            let taken = others
                .iter()
                .any(|item| field(item, SCOPE_FIELD) == Some(VAULT_SCOPE));
            if taken {
                account.as_str()
            } else {
                VAULT_SCOPE
            }
        })
        .to_owned();
    let name = Catalog::shipped()
        .vendor(vendor)
        .map_or(vendor, |definition| definition.display_name.as_str())
        .to_owned();
    let pair = |key: &str, value: &str| KeyValueInput {
        key: key.to_owned(),
        value: Some(value.to_owned()),
    };
    let input = ItemInput {
        title: Some(format!("Delegate: {name}")),
        password: Some(secret.to_owned()),
        tags: vec![tag_of(vendor)],
        key_values: vec![
            pair(KIND_FIELD, kind),
            pair(SCOPE_FIELD, &scope),
            pair(ACCOUNT_FIELD, &account),
        ],
        ..ItemInput::default()
    };
    passwords.create_owned_item(&CALLER, input).await?;
    for item in earlier {
        remove(&passwords, item.id).await?;
    }
    Ok(())
}

/// The credential of `account`: its newest entry with a secret and a kind.
pub async fn read(db: &VaultDb, vendor: &str, account: Uuid) -> Result<Read> {
    let vendor = vendor.to_owned();
    let (legacy, entries) = db
        .read(move |q| {
            let rows = providers::list_providers(q)?;
            let mut unmarked = rows.iter().filter(|row| {
                row.kind == ProviderKind::CliDelegate
                    && row.adapter.as_deref() == Some(vendor.as_str())
                    && row.credentials.as_deref().is_some_and(<[u8]>::is_empty)
            });
            let legacy =
                unmarked.next().is_some_and(|row| row.id == account) && unmarked.next().is_none();
            let tag = ids::fold(&tag_of(&vendor));
            let mut found = Vec::new();
            if let Headers::Items(headers) = PasswordsService::headers_in(
                q,
                &CALLER,
                &grants(),
                crate::passwords::kind::Kinds::Logins,
            )? {
                for header in headers
                    .into_iter()
                    .filter(|h| h.tags.iter().any(|t| ids::fold(&t.name) == tag))
                {
                    found.push(PasswordsService::read_secret_item_in(
                        q,
                        &CALLER,
                        &grants(),
                        &header.id,
                    )?);
                }
            }
            found.sort_by(|a, b| (&b.updated_at, &b.id).cmp(&(&a.updated_at, &a.id)));
            Ok((legacy, found))
        })
        .await?;
    let account = account.to_string();
    Ok(entries
        .into_iter()
        .filter(|item| belongs(item, &account, legacy))
        .find_map(|item| {
            let secret = item.password.clone().filter(|value| !value.is_empty())?;
            let kind = field(&item, KIND_FIELD).filter(|value| !value.is_empty())?;
            Some(Credential {
                kind: kind.to_owned(),
                secret: Zeroizing::new(secret),
            })
        })
        .map_or(Read::Missing, Read::Ready))
}

/// Deletes every credential of `vendor`: for when its last account goes. Nothing to delete is fine.
pub async fn delete(db: &VaultDb, vendor: &str) -> Result<()> {
    let passwords = PasswordsService::new(db.clone());
    for item in entries(&passwords, vendor).await? {
        remove(&passwords, item.id).await?;
    }
    Ok(())
}

/// Deletes the credential of `account` only; other accounts keep theirs. `legacy` as in [`save`].
pub async fn delete_account(db: &VaultDb, vendor: &str, account: Uuid, legacy: bool) -> Result<()> {
    let account = account.to_string();
    let passwords = PasswordsService::new(db.clone());
    for item in entries(&passwords, vendor).await? {
        if belongs(&item, &account, legacy) {
            remove(&passwords, item.id).await?;
        }
    }
    Ok(())
}

/// Deletes one entry for good; one that is already gone is fine.
async fn remove(passwords: &PasswordsService, id: String) -> Result<()> {
    match passwords.delete_owned_item(&CALLER, id).await {
        Ok(()) | Err(HaexError::PasswordsNotFound) => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "delegate_credential_tests.rs"]
mod tests;
