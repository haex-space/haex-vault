//! The update to one profile per external agent (spec 083 FR-006, revised 2026-12-10): before it an
//! external agent could be a member of several profiles and the active one decided; now it is in
//! exactly one and the active profile does not matter. An agent with several memberships keeps the
//! one that applied to it, the others are deleted by ordinary deletes (so every device converges,
//! and nothing is written again), and no agent's rights change.

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use super::{store, Subject, STANDARD_PROFILE_ID};

/// Leaves every external agent in one profile. Returns how many agents had more than one; run on
/// every open, a vault that is current has nothing to do.
///
/// An agent with a row this build cannot read is left alone (it has no right until a write fixes
/// it), and so is every agent while the active value cannot be read: which profile applied is not
/// known then.
pub fn collapse_memberships(tx: &mut CrdtTransaction<'_>) -> haex_crdt::Result<usize> {
    let active = match store::active(tx)? {
        store::Active::Unreadable => return Ok(0),
        store::Active::Unset => STANDARD_PROFILE_ID,
        store::Active::Profile(id) if store::profile(tx, id)?.is_some() => id,
        store::Active::Profile(_) => STANDARD_PROFILE_ID,
    };
    let agents = tx.query_map(
        "SELECT id FROM haex_mcp_agents WHERE kind = 'external'",
        params![],
        |row| row.get::<_, String>(0),
    )?;
    let mut collapsed = 0;
    for id in agents {
        let Ok(id) = Uuid::parse_str(&id) else {
            continue;
        };
        let subject = Subject::Agent(id);
        let memberships = store::memberships(tx, &subject)?;
        if memberships.unreadable || memberships.profiles.len() < 2 {
            continue;
        }
        for profile in memberships
            .profiles
            .iter()
            .filter(|profile| **profile != active)
        {
            store::remove_member(tx, &subject, *profile)?;
        }
        collapsed += 1;
    }
    Ok(collapsed)
}
