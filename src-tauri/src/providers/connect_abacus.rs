//! Connecting Abacus AI from the app (spec 096 US1, `contracts/tauri-commands.md`): the device
//! sign-in of the vendor, run by HaexVault. The user types an e-mail address, confirms an address
//! and a code in the browser, and the device code the service then hands out becomes an entry of
//! the password manager. No terminal, no environment variable, no API key.
//!
//! The flow is a function of its parts (a sign-in client, the vault, the record, a callback for the
//! prompt) so a test drives it against a stand-in of the service. The e-mail address, the code and
//! the device code are never logged or recorded: the record lines carry fixed text only.

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::abacus_signin::{Client, Prompt, Secret, SigninError};
use super::connect::{write_delegate_provider, SignInTarget};
use super::delegate_credential::{self, Read, KIND_DEVICE_CODE, OWN_MARKER};
use crate::adapters::cli_delegate::DelegateVendor;
use crate::cli_tools::record::Record;
use crate::error::{HaexError, Result};
use crate::storage::providers::{self as storage, Provider};
use crate::vault_gate::VaultDb;

/// The vendor id of the flow.
const VENDOR: &str = "abacusai";

/// The reasons the flow ends with that the frontend words (`errors.delegate.*`); never the text of
/// the service, which might echo what was typed.
pub(super) fn failure(error: &SigninError) -> HaexError {
    let reason = match error {
        SigninError::Refused(text) => format!("delegate.signin_refused: abacusai: {text}"),
        SigninError::Expired => "delegate.signin_expired: abacusai".to_owned(),
        SigninError::Cancelled => "delegate.signin_cancelled: abacusai".to_owned(),
        SigninError::Network => "delegate.signin_network: abacusai".to_owned(),
        SigninError::Unexpected => "delegate.signin_unexpected: abacusai".to_owned(),
    };
    HaexError::InvalidInput { reason }
}

/// What an account held before the flow, to put it back when the flow cannot finish.
struct Prior {
    row: Provider,
    legacy: bool,
    credential: Option<(String, Secret)>,
}

async fn prior_of(db: &VaultDb, id: Uuid) -> Result<Option<Prior>> {
    let Some(row) = db.read(move |r| storage::get_provider(r, id)).await? else {
        return Ok(None);
    };
    let legacy = delegate_credential::may_use_legacy(db, VENDOR, id).await?;
    let credential = match delegate_credential::read(db, VENDOR, id).await? {
        Read::Ready(credential) => Some((
            credential.kind().to_owned(),
            Secret::new(credential.secret().to_owned()),
        )),
        Read::Missing => None,
    };
    Ok(Some(Prior {
        row,
        legacy,
        credential,
    }))
}

/// Puts the state from before the flow back: a new account goes again, an existing one gets its
/// credential and its row as they were.
async fn restore(db: &VaultDb, id: Uuid, prior: Option<Prior>) {
    let restored = async {
        let Some(prior) = prior else {
            delegate_credential::delete_account(db, VENDOR, id, false).await?;
            db.write(move |tx| {
                storage::delete_provider(tx, id)?;
                Ok(())
            })
            .await?;
            return Ok::<_, HaexError>(());
        };
        match &prior.credential {
            Some((kind, secret)) => {
                delegate_credential::save(db, VENDOR, kind, secret.expose(), id, prior.legacy)
                    .await?;
            }
            None => delegate_credential::delete_account(db, VENDOR, id, prior.legacy).await?,
        }
        db.write(move |tx| {
            // Restore only the connection fields this sign-in changed. A concurrent rename or
            // enable/disable update must not be rolled back from the old snapshot.
            let Some(mut current) = storage::get_provider(tx, id)? else {
                return Ok(());
            };
            current.base_url = prior.row.base_url;
            current.credentials = prior.row.credentials;
            storage::update_provider(tx, &current)?;
            Ok(())
        })
        .await?;
        Ok(())
    }
    .await;
    if restored.is_err() {
        // Fixed text only: the error may carry what the vault printed.
        log::warn!("the prior Abacus account could not be put back after a failed connect");
    }
}

/// Saves `device_code` and the provider row as one logical operation: the prior credential and row
/// of the account stay until both writes have succeeded, and a failure of either puts the prior
/// state back, so a failed connection leaves no orphan credential, no empty account, and never
/// replaces a working connection with a partial one.
pub(super) async fn save_connection(
    db: &VaultDb,
    target: &SignInTarget,
    device_code: &Secret,
) -> Result<Provider> {
    // Both writes of the connection under the lifecycle of the vendor: a sign-out never lands
    // between the marker and the entry.
    let _lifecycle = super::vendor_lock::hold(VENDOR).await;
    // Read before the row is marked: the marker decides which entry is this account's.
    let prior = match target {
        SignInTarget::Existing(id) => prior_of(db, *id).await?,
        SignInTarget::New { .. } => None,
    };
    let legacy = prior.as_ref().is_some_and(|prior| prior.legacy);
    if let (SignInTarget::Existing(id), true) = (target, legacy) {
        // Keep the old unscoped credential usable until its account-scoped replacement is durable.
        // Saving the replacement first is safe because readers prefer an exact account match.
        if let Err(error) = delegate_credential::save(
            db,
            VENDOR,
            KIND_DEVICE_CODE,
            device_code.expose(),
            *id,
            true,
        )
        .await
        {
            restore(db, *id, prior).await;
            return Err(error);
        }
        return match write_delegate_provider(db, VENDOR, target, OWN_MARKER.to_vec()).await {
            Ok(provider) => Ok(provider),
            Err(error) => {
                restore(db, *id, prior).await;
                Err(error)
            }
        };
    }
    // Commit the provider row first. VaultGate may drop this future when the vault closes, while
    // the password-manager write runs on a blocking thread and can still commit. Having the row
    // in place first ensures that such a late credential commit is never orphaned.
    let provider = write_delegate_provider(db, VENDOR, target, OWN_MARKER.to_vec()).await?;
    if let Err(error) = delegate_credential::save(
        db,
        VENDOR,
        KIND_DEVICE_CODE,
        device_code.expose(),
        provider.id,
        legacy,
    )
    .await
    {
        restore(db, provider.id, prior).await;
        return Err(error);
    }
    Ok(provider)
}

/// Runs the sign-in: `start`, the prompt to `on_prompt`, polling until the person confirms in the
/// browser, then [`save_connection`]. `cancel` ends the polling at once without a further request.
pub(crate) async fn connect(
    client: &Client,
    db: &VaultDb,
    record: &Record,
    target: &SignInTarget,
    email: &Secret,
    cancel: &CancellationToken,
    on_prompt: impl FnOnce(&Prompt),
) -> Result<Provider> {
    let vendor = DelegateVendor::Abacus.as_str();
    record.append("connect_started", &[("vendor", vendor)]);
    let outcome = sign_in(client, db, target, email, cancel, on_prompt).await;
    match &outcome {
        Ok(_) => record.append("connect_finished", &[("vendor", vendor)]),
        Err(_) => record.append("connect_failed", &[("vendor", vendor)]),
    }
    outcome
}

async fn sign_in(
    client: &Client,
    db: &VaultDb,
    target: &SignInTarget,
    email: &Secret,
    cancel: &CancellationToken,
    on_prompt: impl FnOnce(&Prompt),
) -> Result<Provider> {
    // A random id per sign-in: the service tells devices apart by it.
    let device_id = Uuid::new_v4().to_string();
    let prompt = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(failure(&SigninError::Cancelled)),
        prompt = client.start(email, &device_id) => prompt.map_err(|e| failure(&e))?,
    };
    if cancel.is_cancelled() {
        return Err(failure(&SigninError::Cancelled));
    }
    on_prompt(&prompt);
    let device_code = client
        .poll(&prompt, cancel)
        .await
        .map_err(|e| failure(&e))?;
    save_connection(db, target, &device_code).await
}

#[cfg(test)]
#[path = "connect_abacus_tests.rs"]
mod tests;
