//! The pairs the person kept apart (spec 119 FR-008). A pair is offered again once a name, number
//! or address of either contact changed, which the digest of both contacts' keys shows.

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use super::groups::Pair;
use super::keys::Keys;
use crate::contacts::ids::NS_CONTACTS;
use crate::error::Result;
use crate::storage::query::Query;

/// A digest of what the two contacts are compared by, in the order of the pair.
pub fn digest(first: &Keys, second: &Keys) -> String {
    let text = |keys: &Keys| {
        let mut phones = keys.phones.clone();
        phones.sort();
        format!(
            "{}|{}|{}",
            keys.names.iter().cloned().collect::<Vec<_>>().join(";"),
            phones.join(";"),
            keys.emails.iter().cloned().collect::<Vec<_>>().join(";"),
        )
    };
    Uuid::new_v5(
        &NS_CONTACTS,
        format!("{}\n{}", text(first), text(second)).as_bytes(),
    )
    .to_string()
}

/// Whether the person kept this pair apart and neither contact changed since.
pub fn is_kept(q: &mut impl Query, pair: &Pair, digest: &str) -> Result<bool> {
    let stored = q.query_row(
        "SELECT keys_digest FROM haex_contacts_kept_apart_no_sync \
         WHERE first_contact = ?1 AND second_contact = ?2",
        params![pair.first, pair.second],
        |r| r.get::<_, String>(0),
    )?;
    Ok(stored.as_deref() == Some(digest))
}

/// Remembers that the person kept the pair apart.
pub fn keep(tx: &mut CrdtTransaction<'_>, pair: &Pair, digest: &str, now: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO haex_contacts_kept_apart_no_sync (first_contact, second_contact, keys_digest, \
         decided_at) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT (first_contact, second_contact) DO UPDATE SET \
         keys_digest = excluded.keys_digest, decided_at = excluded.decided_at",
        params![pair.first, pair.second, digest, now],
    )?;
    Ok(())
}
