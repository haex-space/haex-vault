//! What this device knows of an extension's removal, development version and state, as far as
//! the holds depend on it (spec 118, research R8). Part of [`super`].
//!
//! The reads take any [`Query`], so the hold policy runs them on the transaction a group is
//! classified in and the receiver on the read-only view.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use haex_crdt::compare_hlc_strings;
use haex_crdt::rusqlite::params;
use uuid::Uuid;

use crate::extensions::ids::{ExtensionName, PublicKey, TablePrefix};
use crate::extensions::registry::status::DeviceStatus;
use crate::storage::query::Query;

/// The registry table of an extension's migrations.
const MIGRATIONS_TABLE: &str = "extension_migrations";

/// The table prefix of an extension's key and name, as the registry stores them.
pub(crate) fn prefix_of(key: &str, name: &str) -> Option<String> {
    let prefix = TablePrefix {
        public_key: PublicKey::parse_case_insensitive(key).ok()?,
        name: ExtensionName::parse(name).ok()?,
    };
    Some(prefix.to_string())
}

/// The removals of extensions this device knows of.
#[derive(Debug, Default)]
pub(crate) struct Removals {
    /// The highest `purge_hlc` per prefix of an extension removed with "delete data": changes
    /// older than it are dropped, also after a later "keep data" removal.
    pub(crate) purges: HashMap<String, String>,
    /// The prefixes whose newest removal deletes data and has not been cleared up for here yet.
    pub(crate) pending: HashSet<String>,
    /// The `purge_hlc` of the newest removal per prefix, of either kind.
    latest: HashMap<String, String>,
    /// The last `purge_hlc` cleared up for, per extension id.
    applied: HashMap<String, String>,
}

/// One extension row of the registry that carries a removal.
struct Removal {
    prefix: String,
    extension_id: String,
    purge_hlc: String,
    purge_data: bool,
}

impl Removals {
    /// Reads the removals the registry records and what this device cleared up (research R11).
    pub(crate) fn read(q: &mut impl Query) -> haex_crdt::Result<Self> {
        type Row = (String, String, String, bool, Option<String>);
        let registered: Vec<Row> = q.query_map(
            "SELECT id, public_key, name, purge_data, purge_hlc FROM extensions",
            &[],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        let cleared: Vec<(String, String, Option<String>)> = q.query_map(
            "SELECT extension_id, purge_hlc, data_purge_hlc FROM extension_purges_applied_no_sync",
            &[],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let mut removals = Self {
            applied: cleared
                .iter()
                .map(|(id, purge_hlc, _)| (id.clone(), purge_hlc.clone()))
                .collect(),
            ..Self::default()
        };
        let mut prefixes: HashMap<String, String> = HashMap::new();
        for (id, key, name, purge_data, purge_hlc) in registered {
            let Some(prefix) = prefix_of(&key, &name) else {
                continue;
            };
            prefixes.insert(id.clone(), prefix.clone());
            if let Some(purge_hlc) = purge_hlc {
                removals.set_purge(Removal {
                    prefix,
                    extension_id: id,
                    purge_hlc,
                    purge_data,
                });
            }
        }
        // A "delete data" removal this device cleared up for keeps filtering after the registry
        // row moved on to a later "keep data" removal.
        for (id, _, data_purge_hlc) in cleared {
            if let (Some(prefix), Some(data_purge_hlc)) = (prefixes.get(&id), data_purge_hlc) {
                removals.raise_purge(prefix, &data_purge_hlc);
            }
        }
        Ok(removals)
    }

    /// Records a removal of an extension. The filter keeps the highest "delete data" removal;
    /// only the newest removal of either kind decides whether a clear-up is still pending.
    fn set_purge(&mut self, removal: Removal) {
        if removal.purge_data {
            self.raise_purge(&removal.prefix, &removal.purge_hlc);
        }
        let newest = self.latest.get(&removal.prefix).is_none_or(|latest| {
            compare_hlc_strings(&removal.purge_hlc, latest) == Ordering::Greater
        });
        if !newest {
            return;
        }
        self.latest
            .insert(removal.prefix.clone(), removal.purge_hlc.clone());
        self.pending.remove(&removal.prefix);
        let cleared = self
            .applied
            .get(&removal.extension_id)
            .is_some_and(|applied| {
                compare_hlc_strings(&removal.purge_hlc, applied) != Ordering::Greater
            });
        if removal.purge_data && !cleared {
            self.pending.insert(removal.prefix);
        }
    }

    /// Raises the "delete data" filter of `prefix` to `purge_hlc` if that is higher.
    fn raise_purge(&mut self, prefix: &str, purge_hlc: &str) {
        let higher = self
            .purges
            .get(prefix)
            .is_none_or(|current| compare_hlc_strings(purge_hlc, current) == Ordering::Greater);
        if higher {
            self.purges.insert(prefix.to_owned(), purge_hlc.to_owned());
        }
    }
}

/// The prefixes of the extensions that are ready or disabled on `device` with every migration it
/// knows of applied: a table or column such an extension lacks is one that a device with an
/// older version still writes (spec 017, FR-037).
pub(crate) fn settled(q: &mut impl Query, device: Uuid) -> haex_crdt::Result<HashSet<String>> {
    let rows: Vec<(String, String)> = q.query_map(
        &format!(
            "SELECT e.public_key, e.name FROM extensions e \
             JOIN extension_device_status s ON s.extension_id = e.id \
             WHERE s.vault_device_uuid = ?1 AND s.status IN ('{}', '{}') \
             AND NOT EXISTS (SELECT 1 FROM {MIGRATIONS_TABLE} m \
               WHERE m.extension_id = e.id AND NOT EXISTS ( \
                 SELECT 1 FROM extension_migrations_applied_no_sync a \
                 WHERE a.extension_id = m.extension_id AND a.name = m.name))",
            DeviceStatus::Ready.as_str(),
            DeviceStatus::Disabled.as_str()
        ),
        params![device.to_string()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(rows
        .iter()
        .filter_map(|(key, name)| prefix_of(key, name))
        .collect())
}

/// The lower-case columns of `table`; `None` when the table does not exist.
pub(crate) fn columns(
    q: &mut impl Query,
    table: &str,
) -> haex_crdt::Result<Option<HashSet<String>>> {
    let names: Vec<String> = q.query_map(
        "SELECT lower(name) FROM pragma_table_info(?1)",
        params![table],
        |r| r.get(0),
    )?;
    Ok((!names.is_empty()).then(|| names.into_iter().collect()))
}
