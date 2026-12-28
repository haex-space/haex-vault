//! Saving connections and proposed connections, with the credential bookkeeping and test outcomes that go with a save.

use super::super::address::{self};
use super::super::model::{ConnectionInput, ConnectionView, CredentialsInput};
use super::super::sftp::keys;
use super::super::{
    credentials, store, Access, ConnectionRow, EndpointScope, Location, Protocol, TestOutcome,
};
use super::link;
use super::{failed, invalid, StorageService};
use crate::error::Result;
use crate::passwords::clock;
use uuid::Uuid;

impl StorageService {
    /// Saves a connection of the user (see the module). A new or changed endpoint gets its scope
    /// anew (research R8); the user may set a local one.
    pub async fn save_connection(&self, input: ConnectionInput) -> Result<ConnectionView> {
        self.save_connection_in(input, None).await
    }

    /// A proposal's new connection, only while its endpoint lies in the `scope` the user confirmed:
    /// one that resolves elsewhere since (DNS rebinding) is invalid before any test (research R8).
    pub async fn save_proposed_connection(
        &self,
        input: ConnectionInput,
        scope: EndpointScope,
    ) -> Result<ConnectionView> {
        self.save_connection_in(input, Some(scope)).await
    }

    pub(super) async fn save_connection_in(
        &self,
        input: ConnectionInput,
        confirmed_scope: Option<EndpointScope>,
    ) -> Result<ConnectionView> {
        let mut endpoint = input.endpoint.as_deref().unwrap_or("").trim().to_owned();
        // A WebDAV address is a folder; with its `/` no server redirects (spec 050 research R2).
        if input.protocol == Protocol::WebDav && !endpoint.is_empty() && !endpoint.ends_with('/') {
            endpoint.push('/');
        }
        let existing = match &input.id {
            Some(id) => Some(self.connection(id).await?),
            None => None,
        };
        // The protocol of a saved connection never changes (spec 050 FR-001).
        if existing
            .as_ref()
            .is_some_and(|e| e.protocol != input.protocol)
        {
            return Err(invalid("protocol"));
        }
        let now = clock::now();
        let mut row = ConnectionRow {
            id: input
                .id
                .clone()
                .unwrap_or_else(|| Uuid::new_v4().to_string()),
            protocol: input.protocol,
            provider_name: input.provider_name.trim().to_owned(),
            provider_kind: input.provider_kind,
            endpoint,
            endpoint_scope: existing
                .as_ref()
                .map_or(EndpointScope::Public, |e| e.endpoint_scope),
            region: input.region.trim().to_owned(),
            addressing: input.addressing,
            host_key: existing.as_ref().and_then(|e| e.host_key.clone()),
            host_key_confirmed_at: existing
                .as_ref()
                .and_then(|e| e.host_key_confirmed_at.clone()),
            credentials_item_id: existing
                .as_ref()
                .map(|e| e.credentials_item_id.clone())
                .unwrap_or_else(|| "pending".to_owned()),
            created_at: existing
                .as_ref()
                .map(|e| e.created_at.clone())
                .unwrap_or_else(|| now.clone()),
            updated_at: now,
        };
        // The host key the user confirmed (SFTP, research R5) is the one accepted from now on.
        if let Some(line) = input.host_key.as_deref() {
            if row.protocol != Protocol::Sftp {
                return Err(invalid("hostKey"));
            }
            let key = keys::parse_host_key(line).ok_or_else(|| invalid("hostKey"))?;
            let line = keys::host_key_line(&key);
            if row.host_key.as_deref() != Some(line.as_str()) {
                row.host_key = Some(line);
                row.host_key_confirmed_at = Some(row.updated_at.clone());
            }
        }
        store::check_draft(&row)?;
        let url = address::endpoint_url(&Location::of(&row, &input.bucket_for_test))
            .map_err(|_| invalid("endpoint"))?;

        let generated = match &input.credentials {
            Some(CredentialsInput::GeneratedKey { key_id, .. }) => Some(key_id.clone()),
            _ => None,
        };
        let new_credentials = match input.credentials {
            Some(credentials) => Some(self.resolve(credentials, row.protocol).await?),
            None => None,
        };
        let moved = existing.as_ref().is_none_or(|e| {
            e.endpoint != row.endpoint
                || e.region != row.region
                || e.addressing != row.addressing
                || e.host_key != row.host_key
        });
        let test_with = match (&new_credentials, &existing) {
            (Some(resolved), _) => Some(resolved.credentials().clone()),
            (None, None) => return Err(invalid("credentials")),
            (None, Some(e)) if moved => Some(
                credentials::read(
                    &self.passwords,
                    &self.db,
                    &e.credentials_item_id,
                    e.protocol,
                )
                .await?,
            ),
            (None, Some(_)) => None,
        };
        if test_with.is_some() && !store::target_ok(row.protocol, &input.bucket_for_test) {
            return Err(invalid(store::target_field(row.protocol)));
        }
        if moved {
            row.endpoint_scope = self.scope_of(&url).await?;
        }
        if confirmed_scope.is_some_and(|scope| scope != row.endpoint_scope) {
            return Err(invalid("endpoint"));
        }
        let tested = test_with.is_some();
        if let Some(credentials) = test_with {
            let access = Access {
                location: Location::of(&row, &input.bucket_for_test),
                credentials,
            };
            let result = self.probe_creating(&access, input.create_folder).await?;
            failed(result)?;
        }

        let old_item = existing.as_ref().map(|e| e.credentials_item_id.clone());
        if let Some(resolved) = &new_credentials {
            row.credentials_item_id = self.link(&row, resolved).await?;
        }
        let written = row.clone();
        if let Err(error) = self
            .db
            .write(move |tx| Ok(store::put_connection(tx, &written)?))
            .await
        {
            if new_credentials
                .as_ref()
                .is_some_and(link::Resolved::creates)
            {
                credentials::delete(&self.passwords, &row.credentials_item_id).await?;
            }
            return Err(error);
        }
        if let Some(resolved) = &new_credentials {
            self.tag_chosen(resolved).await;
        }
        if let (Some(_), Some(old)) = (&new_credentials, old_item) {
            if old != row.credentials_item_id {
                self.delete_credentials_if_unused(&old).await;
            }
        }
        // A generated key is in the password manager now; the process forgets it (FR-008).
        if let Some(key_id) = generated {
            keys::pending().take(&key_id);
        }
        // Only now: a failed test saves nothing (FR-003).
        if tested {
            self.record_for_bucket(&row.id, &input.bucket_for_test, TestOutcome::Passed)
                .await?;
        }
        self.view_of(&row).await
    }

    /// Remembers `outcome` for the storages of the connection on `bucket`.
    pub(super) async fn record_for_bucket(
        &self,
        connection_id: &str,
        bucket: &str,
        outcome: TestOutcome,
    ) -> Result<()> {
        let (connection_id, bucket) = (connection_id.to_owned(), bucket.to_owned());
        self.db
            .write(move |tx| {
                let now = clock::now();
                for storage in store::storages(tx)? {
                    if storage.connection_id == connection_id && storage.bucket == bucket {
                        store::record_test(tx, &storage.id, outcome, &now)?;
                    }
                }
                Ok(())
            })
            .await
    }

    /// Attempts to delete an unreferenced credential entry, logging deletion failures.
    /// A failed reference lookup leaves the entry in place.
    pub(super) async fn delete_credentials_if_unused(&self, item_id: &str) {
        let id = item_id.to_owned();
        let in_use = self
            .db
            .read(move |q| Ok(store::credentials_in_use(q, &id)?))
            .await;
        if let Ok(false) = in_use {
            if let Err(error) = credentials::delete(&self.passwords, item_id).await {
                log::warn!("remote storage: old credentials entry not deleted: {error}");
            }
        }
    }
}
