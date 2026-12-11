//! Whether this vault is the published test vault (spec 111 FR-005).
//!
//! The recognition by identity and by the fingerprint of the entries arrives with stage B, together
//! with the vault itself. Until then no vault is the published one, so only a declaration makes a
//! vault a test vault.

use crate::storage::query::Query;

/// `true` when the open vault is the published test vault.
pub fn is_published(_q: &mut impl Query) -> haex_crdt::Result<bool> {
    Ok(false)
}
