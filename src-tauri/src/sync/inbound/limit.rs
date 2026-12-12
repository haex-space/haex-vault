//! The state an extension shows when its held groups reach the limit (spec 017, research R10;
//! spec 118, FR-009). Part of [`super`].

use std::collections::BTreeSet;

use haex_crdt::Database;

use crate::extensions::registry::status::mark_parked_limit;
use crate::sync::hold_policy::prefix_of;

/// Records on this device that the held groups of the extensions with `prefixes` reached their
/// limit: its state there says so until it is installed there or removed with "delete data". An
/// extension that is not registered here has no state to show it in; a registry row can arrive on
/// a later page than the group that filled the limit, so the receiver asks again with every
/// prefix of the pull.
pub(super) fn note_limited(
    db: &Database,
    prefixes: &BTreeSet<String>,
    now_ms: i64,
) -> haex_crdt::Result<()> {
    if prefixes.is_empty() {
        return Ok(());
    }
    let device = db.device_id();
    db.write(|tx| {
        let registered: Vec<(String, String, String)> = tx.query_map(
            "SELECT id, public_key, name FROM extensions WHERE state = 'installed'",
            &[],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        for (id, key, name) in registered {
            let Ok(id) = uuid::Uuid::parse_str(&id) else {
                continue;
            };
            if prefix_of(&key, &name).is_some_and(|prefix| prefixes.contains(&prefix)) {
                mark_parked_limit(tx, id, device, now_ms).map_err(haex_crdt::Error::from)?;
            }
        }
        Ok(())
    })
}
