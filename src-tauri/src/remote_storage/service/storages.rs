//! Saving, testing and creating the folder of a storage, and reading what it holds.

use super::super::model::{LastTest, StorageInput, StorageView, StorageWarning, TestResult};
use super::super::probe::probe;
use super::super::{
    credentials, store, Access, CredentialsState, Location, StorageRow, TestOutcome,
};
use super::{failed, StorageService};
use crate::error::{HaexError, Result};
use crate::passwords::clock;
use uuid::Uuid;

impl StorageService {
    /// Saves a storage; a new one or a new bucket is tested first.
    pub async fn save_storage(&self, input: StorageInput) -> Result<StorageView> {
        let existing = match &input.id {
            Some(id) => Some(self.storage(id).await?),
            None => None,
        };
        let connection_id = existing.as_ref().map_or_else(
            || input.connection_id.clone(),
            |storage| storage.connection_id.clone(),
        );
        let connection = self.connection(&connection_id).await?;
        let now = clock::now();
        let row = StorageRow {
            id: input.id.unwrap_or_else(|| Uuid::new_v4().to_string()),
            connection_id,
            name: input.name.trim().to_owned(),
            bucket: input.bucket.trim().to_owned(),
            created_at: existing
                .as_ref()
                .map_or_else(|| now.clone(), |e| e.created_at.clone()),
            updated_at: now.clone(),
        };
        store::check_storage(&row, connection.protocol)?;
        let tested = if existing.as_ref().is_none_or(|e| e.bucket != row.bucket) {
            let credentials = credentials::read(
                &self.passwords,
                &self.db,
                &connection.credentials_item_id,
                connection.protocol,
            )
            .await?;
            let access = Access {
                location: Location::of(&connection, &row.bucket),
                credentials,
            };
            let result = self.probe_creating(&access, input.create_folder).await?;
            failed(result)?;
            Some(LastTest {
                at: now,
                outcome: TestOutcome::Passed,
            })
        } else {
            None
        };
        let written = row.clone();
        let record = tested.clone();
        self.db
            .write(move |tx| {
                store::put_storage(tx, &written)?;
                if let Some(test) = &record {
                    store::record_test(tx, &written.id, test.outcome, &test.at)?;
                }
                Ok(())
            })
            .await?;
        let nested = self.nested_folder(&row).await?;
        let (id, last) = (row.id.clone(), tested);
        let (extensions, last_test) = self
            .db
            .read(move |q| {
                let last_test = match last {
                    Some(test) => Some(test),
                    None => store::tests(q)?
                        .remove(&id)
                        .map(|(at, outcome)| LastTest { at, outcome }),
                };
                Ok((store::extensions_of(q, &id)?, last_test))
            })
            .await?;
        Ok(StorageView {
            id: row.id,
            connection_id: row.connection_id,
            name: row.name,
            bucket: row.bucket,
            last_test,
            extensions,
            warning: nested.then_some(StorageWarning::NestedFolder),
        })
    }

    /// Whether another storage of the same WebDAV or SFTP connection has its folder inside or
    /// around the folder of `row` (spec 050 FR-003): a warning, not an error.
    pub(super) async fn nested_folder(&self, row: &StorageRow) -> Result<bool> {
        let row = row.clone();
        self.db
            .read(move |q| {
                let tree = store::connection(q, &row.connection_id)?
                    .is_some_and(|connection| connection.protocol.is_tree());
                let within = |inner: &str, outer: &str| {
                    outer.is_empty() || inner == outer || inner.starts_with(&format!("{outer}/"))
                };
                Ok(tree
                    && store::storages(q)?.iter().any(|other| {
                        other.id != row.id
                            && other.connection_id == row.connection_id
                            && (within(&other.bucket, &row.bucket)
                                || within(&row.bucket, &other.bucket))
                    }))
            })
            .await
    }

    /// Creates the missing folder of the saved storage `storage_id` on the user's word (spec 050
    /// FR-006), with missing folders above it, then tests it and remembers the outcome.
    pub async fn create_folder(&self, storage_id: &str) -> Result<TestResult> {
        let access = self.access_of(storage_id).await?;
        let result = self.probe_creating(&access, true).await?;
        self.record(storage_id, result.outcome).await?;
        Ok(TestResult {
            outcome: result.outcome,
            leftover_key: result.leftover_key,
            host_key: result.host_key,
        })
    }

    /// The test of `access`; when it finds the folder of a WebDAV or SFTP storage missing and
    /// `create` says so, haex-vault makes the folder (with missing folders above it) and tests again.
    /// Never makes a folder without `create` (FR-006).
    pub(super) async fn probe_creating(
        &self,
        access: &Access,
        create: bool,
    ) -> Result<super::super::probe::ProbeResult> {
        let first = probe(self.store.as_ref(), access).await;
        let folder = access.location.bucket.clone();
        if first.outcome != TestOutcome::FolderMissing || !create || folder.is_empty() {
            return Ok(first);
        }
        let mut root = access.clone();
        root.location.bucket = String::new();
        let deadline = tokio::time::Instant::now() + super::super::probe::TEST_TIME;
        if let Err(error) = self
            .store
            .put(&root, &format!("{folder}/"), Vec::new(), deadline)
            .await
        {
            log::warn!("remote storage: folder not created: {error}");
            return Ok(super::super::probe::ProbeResult {
                host_key: None,
                outcome: super::super::probe::outcome_of_write(error, true),
                leftover_key: None,
            });
        }
        Ok(probe(self.store.as_ref(), access).await)
    }

    /// What the storage holds and may hold, for the sidebar of the file browser. `None` where the
    /// provider cannot tell (S3) or does not answer in time: the sidebar then shows nothing. A
    /// storage whose credentials are missing is an error, as for every other call.
    pub async fn space(&self, storage_id: &str) -> Result<Option<super::super::StorageSpace>> {
        let access = self.access_of(storage_id).await?;
        let deadline = tokio::time::Instant::now() + super::super::probe::TEST_TIME;
        Ok(self
            .store
            .space(&access, deadline)
            .await
            .unwrap_or_else(|error| {
                log::debug!("remote storage: the space of a storage is not known: {error}");
                None
            }))
    }

    /// Tests a storage and remembers the outcome on this device.
    pub async fn test_storage(&self, storage_id: &str) -> Result<TestResult> {
        let access = match self.access_of(storage_id).await {
            Ok(access) => access,
            Err(error @ HaexError::StorageCredentialsUnavailable { state }) => {
                if state == CredentialsState::Missing {
                    self.record(storage_id, TestOutcome::AccessDenied).await?;
                }
                return Err(error);
            }
            Err(error) => return Err(error),
        };
        let result = probe(self.store.as_ref(), &access).await;
        self.record(storage_id, result.outcome).await?;
        Ok(TestResult {
            outcome: result.outcome,
            leftover_key: result.leftover_key,
            host_key: result.host_key,
        })
    }

    /// Remembers the outcome of a test or of a call of an extension (data-model.md).
    pub async fn record(&self, storage_id: &str, outcome: TestOutcome) -> Result<()> {
        let id = storage_id.to_owned();
        self.db
            .write(move |tx| Ok(store::record_test(tx, &id, outcome, &clock::now())?))
            .await
    }
}
