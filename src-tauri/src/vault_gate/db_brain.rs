//! The vault's database as haex-brain's [`Transactions`] (haex-brain research R17): `brain-kb`
//! operations that read, fetch outside any transaction and then write take it. A write runs in
//! one [`haex_crdt::Database::write`] transaction like [`VaultDb::write_blocking`], so every brain
//! row gets the transaction HLC and its signatures, and wakes the sync service after a commit. The
//! caller's error comes back as itself, an error of haex-crdt as `StoreError::Crdt`. Both calls
//! block: callers run them off the async runtime.

use brain_store::db::{CrdtTransaction, Reader, Transactions};
use brain_store::StoreError;
use haex_crdt::Database;

use super::VaultDb;

#[cfg(test)]
#[path = "db_brain_tests.rs"]
mod tests;

impl Transactions for VaultDb {
    fn read<R, E>(&self, f: impl FnOnce(&mut Reader<'_, '_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static,
    {
        <Database as Transactions>::read(&self.db, f)
    }

    fn write<R, E>(&self, f: impl FnOnce(&mut CrdtTransaction<'_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static,
    {
        let value = <Database as Transactions>::write(&self.db, f)?;
        self.sync_notify.notify_one();
        Ok(value)
    }
}
