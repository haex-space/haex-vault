//! The digest of what the sync would send (spec 111 R10, research A2, SC-009).
//!
//! The run takes it before and after; equal digests prove that no check wrote to a table that
//! syncs. It reads what `serve_pull_with_budget` reads, the cells of every synced table and of the
//! delete log, but before the served cap drops any: a write into a row that a parked group holds
//! back would not show in a pull now and would be sent later. The `_no_sync` tables of the
//! self-test are outside it by name.

use haex_crdt::{Database, ScanFilters};
use sha2::{Digest, Sha256};

use crate::storage::query;
use crate::sync::replica::synced_tables;

const DOMAIN: &[u8] = b"haex-vault selftest sync digest v1";

/// A SHA-256 over every synced cell as the scan reads it: table, row key, column, value, the HLC
/// it would be delivered with and the device that wrote it, in the order of table, row key and
/// column.
pub fn sync_digest(db: &Database) -> haex_crdt::Result<[u8; 32]> {
    let tables = query::read(db, |r| synced_tables(r))?;
    let mut cells = Vec::new();
    for table in tables {
        cells.extend(db.scan_table_for_local_changes(&table, None, ScanFilters::default())?);
    }
    cells.sort_by(|a, b| {
        (&a.table_name, &a.row_pks, &a.column_name).cmp(&(
            &b.table_name,
            &b.row_pks,
            &b.column_name,
        ))
    });
    let mut hasher = Sha256::new();
    put(&mut hasher, DOMAIN);
    for cell in &cells {
        put(&mut hasher, cell.table_name.as_bytes());
        put(&mut hasher, cell.row_pks.as_bytes());
        put(&mut hasher, cell.column_name.as_bytes());
        put(&mut hasher, cell.value.to_string().as_bytes());
        put(&mut hasher, cell.delivery_hlc().as_bytes());
        put(&mut hasher, cell.device_id.as_bytes());
    }
    Ok(hasher.finalize().into())
}

/// A length prefix keeps two neighbouring values from running into each other.
fn put(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value);
}
