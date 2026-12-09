//! What the settings do with connections and storages (spec 038 US1, spec 050 US1,
//! contracts/tauri-commands.md):
//! list, save after a passed test, test, preview a removal and remove. The Tauri commands in
//! [`super::commands`] only call this; extensions reach storages through [`StorageService::access_of`]
//! (PR D).
//!
//! A new connection, new credentials and a changed endpoint, region or addressing are tested
//! before anything is saved (FR-003); a failed test saves nothing, also no credentials (SC-004).

use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;

use super::address::{self, AddressError, Resolver};
use super::model::{LastTest, StorageOverview, StorageView};
use super::{
    credentials, store, Access, ConnectionRow, EndpointScope, Location, ObjectStore, StorageRow,
    TestOutcome,
};
use crate::error::{HaexError, Result};
use crate::passwords::service::PasswordsService;
use crate::vault_gate::VaultDb;

mod connections;
mod removal;
mod storages;

/// How long haex-vault waits for the addresses of an endpoint when it is set.
const RESOLVE_TIME: Duration = Duration::from_secs(10);

/// Storage connections over the open vault and a provider.
pub struct StorageService {
    db: VaultDb,
    passwords: PasswordsService,
    store: Arc<dyn ObjectStore>,
    resolver: Arc<dyn Resolver>,
}

/// Builds a validation error identifying the rejected input field.
fn invalid(field: &str) -> HaexError {
    HaexError::StorageInvalid {
        field: field.to_owned(),
    }
}

/// A test that did not get as far as the provider: its address is not known.
fn unreachable() -> HaexError {
    HaexError::StorageTestFailed {
        outcome: TestOutcome::Unreachable,
        leftover_key: None,
        host_key: None,
    }
}

/// Accepts a passed probe or returns its failure outcome and possible leftover object key.
fn failed(result: super::probe::ProbeResult) -> Result<()> {
    match result.outcome {
        TestOutcome::Passed => Ok(()),
        outcome => Err(HaexError::StorageTestFailed {
            outcome,
            leftover_key: result.leftover_key,
            host_key: result.host_key,
        }),
    }
}

impl StorageService {
    /// A storage service over the vault, its password manager, a provider and a resolver.
    pub fn new(
        db: VaultDb,
        passwords: PasswordsService,
        store: Arc<dyn ObjectStore>,
        resolver: Arc<dyn Resolver>,
    ) -> Self {
        Self {
            db,
            passwords,
            store,
            resolver,
        }
    }

    /// The scope of the endpoint `url` as it is set now (research R8): an address haex-vault never
    /// reaches, a mix of local and public ones or `http` to a public host is an invalid endpoint, a
    /// name without addresses an unreachable one.
    async fn scope_of(&self, url: &Url) -> Result<EndpointScope> {
        match tokio::time::timeout(RESOLVE_TIME, address::scope_of(url, self.resolver.as_ref()))
            .await
        {
            Ok(Ok(scope)) => Ok(scope),
            Ok(Err(AddressError::Unresolved)) | Err(_) => Err(unreachable()),
            Ok(Err(AddressError::Invalid | AddressError::NotAllowed)) => Err(invalid("endpoint")),
        }
    }

    /// Every connection and storage with the state of its credentials and its last test here.
    pub async fn overview(&self) -> Result<StorageOverview> {
        self.db
            .read(|q| {
                let tests = store::tests(q)?;
                let mut connections = Vec::new();
                for row in store::connections(q)? {
                    let state = credentials::state_in(q, &row.credentials_item_id, row.protocol)?;
                    let entry = credentials::entry(q, &row.credentials_item_id)?;
                    connections.push(view(&row, state, entry));
                }
                let mut storages = Vec::new();
                for row in store::storages(q)? {
                    storages.push(StorageView {
                        extensions: store::extensions_of(q, &row.id)?,
                        last_test: tests.get(&row.id).map(|(at, outcome)| LastTest {
                            at: at.clone(),
                            outcome: *outcome,
                        }),
                        id: row.id,
                        connection_id: row.connection_id,
                        name: row.name,
                        bucket: row.bucket,
                        warning: None,
                    });
                }
                Ok(StorageOverview {
                    connections,
                    storages,
                })
            })
            .await
    }

    /// Loads a connection by ID, returning `StorageNotFound` when it is absent.
    pub async fn connection(&self, id: &str) -> Result<ConnectionRow> {
        let id = id.to_owned();
        self.db
            .read(move |q| Ok(store::connection(q, &id)?))
            .await?
            .ok_or(HaexError::StorageNotFound)
    }

    /// Loads a storage by ID, returning `StorageNotFound` when it is absent.
    pub async fn storage(&self, id: &str) -> Result<StorageRow> {
        let id = id.to_owned();
        self.db
            .read(move |q| Ok(store::storage(q, &id)?))
            .await?
            .ok_or(HaexError::StorageNotFound)
    }

    /// What a call needs to reach the storage `id`: its location and the connection's
    /// credentials, or [`HaexError::StorageCredentialsUnavailable`].
    pub async fn access_of(&self, storage_id: &str) -> Result<Access> {
        let storage = self.storage(storage_id).await?;
        let connection = self.connection(&storage.connection_id).await?;
        let credentials = credentials::read(
            &self.passwords,
            &self.db,
            &connection.credentials_item_id,
            connection.protocol,
        )
        .await?;
        Ok(Access {
            location: Location::of(&connection, &storage.bucket),
            credentials,
        })
    }
}

#[path = "service_host_key.rs"]
mod host_key;

#[path = "service_credentials.rs"]
mod credentials_input;
use credentials_input::credentials_of;

#[path = "service_link.rs"]
mod link;
use link::view;
