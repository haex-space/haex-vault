//! Previewing and carrying out the removal of storages and connections.

use super::super::model::{RemovalPreview, RemovalTarget};
use super::super::{credentials, store, StorageRow};
use super::StorageService;
use crate::error::{HaexError, Result};
use std::collections::BTreeSet;

impl StorageService {
    /// The storages and extensions a removal takes with it (FR-007).
    pub async fn removal_preview(&self, target: RemovalTarget) -> Result<RemovalPreview> {
        self.db
            .read(move |q| {
                let storages: Vec<StorageRow> = match (&target.connection_id, &target.storage_id) {
                    (_, Some(id)) => {
                        vec![store::storage(q, id)?.ok_or(HaexError::StorageNotFound)?]
                    }
                    (Some(id), None) => {
                        store::connection(q, id)?.ok_or(HaexError::StorageNotFound)?;
                        store::storages(q)?
                            .into_iter()
                            .filter(|s| s.connection_id == *id)
                            .collect()
                    }
                    (None, None) => return Err(HaexError::StorageNotFound.into()),
                };
                let mut extensions = BTreeSet::new();
                for storage in &storages {
                    extensions.extend(store::extensions_of(q, &storage.id)?);
                }
                Ok(RemovalPreview {
                    storages: storages.into_iter().map(|s| s.name).collect(),
                    extensions: extensions.into_iter().collect(),
                })
            })
            .await
    }

    /// Removes a storage and the permissions that name it, in one write.
    pub async fn remove_storage(&self, storage_id: &str) -> Result<()> {
        self.storage(storage_id).await?;
        let id = storage_id.to_owned();
        self.db
            .write(move |tx| Ok(store::remove_storage(tx, &id)?))
            .await
    }

    /// Removes a connection with its storages, then its credentials entry for good when no other
    /// connection uses it.
    pub async fn remove_connection(&self, connection_id: &str) -> Result<()> {
        let id = connection_id.to_owned();
        let unused = self
            .db
            .write(move |tx| Ok(store::remove_connection(tx, &id)?))
            .await?;
        if let Some(item_id) = unused {
            credentials::delete(&self.passwords, &item_id).await?;
        }
        Ok(())
    }
}
