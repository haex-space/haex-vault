//! The `auth.json` of a Codex run folder. Codex may refresh its token while it runs, and the
//! refresh token it had is then spent: the new file is stored before the folder is removed. The
//! content is a credential and is never logged.

use std::path::Path;

use uuid::Uuid;

use crate::adapters::AdapterError;
use crate::cli_tools::runtime::RunFolder;
use crate::storage::providers;
use crate::vault_gate::VaultDb;

#[path = "codex_recovery.rs"]
mod recovery;

const AUTH_FILE: &str = "auth.json";

/// The provider row a run's credential comes from and goes back to.
#[derive(Clone)]
pub(super) struct CredentialStore {
    pub database: VaultDb,
    pub provider_id: Uuid,
}

/// The `auth.json` Codex left in `folder`.
pub(super) async fn read_auth(folder: &Path) -> std::io::Result<Vec<u8>> {
    tokio::fs::read(folder.join(AUTH_FILE)).await
}

/// Whether two `auth.json` files are of the same account, so one only replaced the other's tokens.
pub(crate) fn same_codex_account(before: &[u8], after: &[u8]) -> bool {
    let account = |bytes: &[u8]| {
        serde_json::from_slice::<serde_json::Value>(bytes)
            .ok()?
            .pointer("/tokens/account_id")?
            .as_str()
            .map(str::to_owned)
    };
    account(before).is_some_and(|id| !id.trim().is_empty() && account(after) == Some(id))
}

/// A run folder that holds the account's `auth.json`. Dropping it stores a changed file and then
/// removes the folder, so a finished, failed, stopped and aborted run all keep the new token.
pub(super) struct AuthFolder {
    run: RunFolder,
    written: Vec<u8>,
    store: Option<CredentialStore>,
}

impl AuthFolder {
    /// Writes the stored credential into `run`. An adapter lives longer than one run, so the row
    /// is read again: `credentials` may hold a token an earlier run has already spent.
    pub(super) async fn create(
        run: RunFolder,
        credentials: Vec<u8>,
        store: Option<CredentialStore>,
    ) -> Result<Self, AdapterError> {
        let credentials = match &store {
            Some(store) => {
                let id = store.provider_id;
                let row = store
                    .database
                    .read(move |r| providers::get_provider(r, id))
                    .await
                    .map_err(|_| AdapterError::Http {
                        reason: "failed to read the codex credential".into(),
                    })?;
                match row {
                    // A signed-out row has none.
                    Some(row) => row.credentials.unwrap_or_default(),
                    None => credentials,
                }
            }
            None => credentials,
        };
        if credentials.is_empty() {
            return Err(AdapterError::InvalidCredentials);
        }
        let credentials = match &store {
            Some(store) => recovery::recover(run.home(), store, credentials)
                .await
                .map_err(|()| AdapterError::Http {
                    reason: "failed to restore the refreshed codex credential".into(),
                })?,
            None => credentials,
        };
        tokio::fs::write(run.path().join(AUTH_FILE), &credentials)
            .await
            .map_err(|error| AdapterError::Http {
                reason: format!("failed to write codex auth.json: {error}"),
            })?;
        Ok(Self {
            run,
            written: credentials,
            store,
        })
    }

    pub(super) fn matches_account(&self, expected: &[u8]) -> bool {
        self.written == expected || same_codex_account(expected, &self.written)
    }

    pub(super) fn run(&self) -> &RunFolder {
        &self.run
    }
}

impl Drop for AuthFolder {
    fn drop(&mut self) {
        let Some(store) = &self.store else {
            return;
        };
        let Ok(refreshed) = std::fs::read(self.run.path().join(AUTH_FILE)) else {
            return;
        };
        // A program stopped while writing leaves half a file, which must not replace a good one.
        let whole = serde_json::from_slice::<serde_json::Value>(&refreshed)
            .is_ok_and(|value| value.is_object());
        if refreshed == self.written || !whole {
            return;
        }
        let (id, written) = (store.provider_id, &self.written);
        // Only over what this run started with: a sign-in or another run that stored something
        // since then wins.
        // Retry transient write failures with the same compare-and-set. A competing
        // sign-in always wins, including between attempts.
        for _ in 0..3 {
            if store
                .database
                .write_blocking(|tx| providers::replace_credentials(tx, id, written, &refreshed))
                .is_ok()
            {
                return;
            }
        }
        if recovery::save(self.run.home(), id, written, &refreshed).is_err() {
            log::error!("a refreshed delegate credential could not be stored or recovered");
        }
    }
}

#[cfg(test)]
#[path = "codex_auth_tests.rs"]
mod tests;
