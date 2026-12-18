//! Hidden merge redirects for device-local phone mappings left behind while a device is offline.

use std::collections::BTreeSet;

use haex_crdt::rusqlite::params;

use crate::error::{HaexError, Result};
use crate::storage::query::Query;

/// Internal value filtered from the address book and read-only to older versions.
pub const MERGED_INTO_KIND: &str = "haex:merged_into";

/// Follows merge markers so local phone mappings reach the surviving contact.
pub fn canonical_id(q: &mut impl Query, contact_id: &str) -> Result<String> {
    let mut current = contact_id.to_owned();
    let mut visited = BTreeSet::new();
    for _ in 0..64 {
        if !visited.insert(current.clone()) {
            return Err(HaexError::ContactsInvalid {
                reason: "contact merge redirects contain a cycle".into(),
            });
        }
        let next = q.query_row(
            "SELECT value FROM haex_contacts_values WHERE contact_id = ?1 AND kind = ?2",
            params![current, MERGED_INTO_KIND],
            |row| row.get::<_, String>(0),
        )?;
        match next {
            Some(next) => current = next,
            None => return Ok(current),
        }
    }
    Err(HaexError::ContactsInvalid {
        reason: "contact merge redirects exceed the supported depth".into(),
    })
}
