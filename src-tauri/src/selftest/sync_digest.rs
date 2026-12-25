//! What the sync would send that this device wrote (spec 111 R10, research A2, SC-009).
//!
//! The run takes it before and after; a cell in the second that the first lacks is a write of the
//! run into a table that syncs. It reads what `serve_pull_with_budget` reads, the cells of every
//! synced table and of the delete log, but before the served cap drops any: a write into a row that
//! a parked group holds back would not show in a pull now and would be sent later. The `_no_sync`
//! tables of the self-test are outside it by name, and so is the own contact card ([`OWN_CARD`]).
//!
//! Two things keep a concurrent sync from failing a run that wrote nothing. All tables are read in
//! one hold of the connection, so no commit falls between two tables and the digest is one state of
//! the vault. And only the cells this device wrote are in it: a run writes through the triggers of
//! this vault, which stamp every cell with the HLC of this device, so a cell the run wrote is
//! always one of them, while a cell an inbound apply brings carries the HLC of the device that
//! wrote it. An inbound apply can also replace a cell of this device by a newer one of another
//! device; that makes a cell leave the digest, never enter it, which is why the proof asks for
//! cells that came in and not for equal digests.

use std::collections::{BTreeSet, HashMap};

use haex_crdt::{scan_table_for_local_changes, Database, ScanFilters};
use sha2::{Digest, Sha256};

use crate::storage::query::Raw;
use crate::sync::replica::synced_tables;

/// The own contact card. The app signs it anew whenever the device list or a relay changes, whether
/// or not a run is in progress, so its cells say nothing about what a run wrote.
const OWN_CARD: &str = "haex_contacts_own_card";

const DOMAIN: &[u8] = b"haex-vault selftest sync digest v2";

/// A fingerprint of every synced cell this device wrote, as the scan reads it: table, row key,
/// column, value, the HLC it would be delivered with and the device that wrote it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncDigest {
    /// The fingerprint of each cell and the table it is in.
    cells: HashMap<[u8; 32], String>,
}

impl SyncDigest {
    /// A digest of the given cell fingerprints with their tables.
    pub fn from_cells(cells: impl IntoIterator<Item = ([u8; 32], String)>) -> Self {
        Self {
            cells: cells.into_iter().collect(),
        }
    }

    /// How many cells this digest holds that `before` lacks: what was written since `before`. A
    /// cell that `before` holds and this lacks is not counted, an inbound apply may have replaced
    /// it.
    pub fn written_since(&self, before: &SyncDigest) -> usize {
        self.new_since(before).count()
    }

    /// The tables of those cells, so a report says where the write went.
    pub fn tables_written_since<'a>(&'a self, before: &'a SyncDigest) -> BTreeSet<&'a str> {
        self.new_since(before).collect()
    }

    /// The table of every cell this digest holds that `before` lacks.
    fn new_since<'a>(&'a self, before: &'a SyncDigest) -> impl Iterator<Item = &'a str> {
        self.cells
            .iter()
            .filter(|(cell, _)| !before.cells.contains_key(*cell))
            .map(|(_, table)| table.as_str())
    }
}

/// The digest of this vault now, read in one hold of the connection. The scanner of haex-crdt takes
/// the connection itself, and only on it can the table list and every scan be read from one state of
/// the vault; the read view has no scan, and a scan of its own per table locks the connection once
/// per table. It only reads.
#[allow(clippy::disallowed_methods)]
pub fn sync_digest(db: &Database) -> haex_crdt::Result<SyncDigest> {
    let device = db.device_id();
    let device_text = device.to_string();
    let filters = ScanFilters {
        origin_node: Some(device),
        ..ScanFilters::default()
    };
    db.with_connection(|conn| {
        let mut cells = HashMap::new();
        for table in synced_tables(&mut Raw(conn))? {
            if table == OWN_CARD {
                continue;
            }
            for cell in scan_table_for_local_changes(conn, &table, None, &device_text, filters)? {
                let mut hasher = Sha256::new();
                put(&mut hasher, DOMAIN);
                put(&mut hasher, cell.table_name.as_bytes());
                put(&mut hasher, cell.row_pks.as_bytes());
                put(&mut hasher, cell.column_name.as_bytes());
                put(&mut hasher, cell.value.to_string().as_bytes());
                put(&mut hasher, cell.delivery_hlc().as_bytes());
                put(&mut hasher, cell.device_id.as_bytes());
                cells.insert(hasher.finalize().into(), cell.table_name);
            }
        }
        Ok(SyncDigest { cells })
    })
}

/// A length prefix keeps two neighbouring values from running into each other.
fn put(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value);
}
