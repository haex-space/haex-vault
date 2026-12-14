//! The declaration of a test vault and the reference-device mark (spec 111 R4, FR-007, FR-009).
//!
//! Everything is one row of `selftest_state_no_sync`, so a copy of the vault file keeps it and a
//! sync never carries it. The published test vault needs no declaration and cannot end one.

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;

use crate::error::HaexError;
use crate::storage::query::Query;

/// The one row of `selftest_state_no_sync`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub declared: bool,
    pub declared_at_ms: Option<i64>,
    pub reference_device: bool,
    /// The diagnostic log level before the active run, to restore it at the next start.
    pub level_before: Option<String>,
    pub active_run: Option<String>,
}

/// Reads the state row.
pub fn read_state(q: &mut impl Query) -> haex_crdt::Result<State> {
    let row = q.query_row(
        "SELECT declared, declared_at_ms, reference_device, level_before, active_run \
         FROM selftest_state_no_sync WHERE id = 1",
        params![],
        |r| {
            Ok(State {
                declared: r.get::<_, i64>(0)? != 0,
                declared_at_ms: r.get(1)?,
                reference_device: r.get::<_, i64>(2)? != 0,
                level_before: r.get(3)?,
                active_run: r.get(4)?,
            })
        },
    )?;
    // The migration inserts the row; a vault without it is as if nothing was declared.
    Ok(row.unwrap_or(State {
        declared: false,
        declared_at_ms: None,
        reference_device: false,
        level_before: None,
        active_run: None,
    }))
}

fn refuse(reason: &str) -> haex_crdt::Error {
    HaexError::InvalidInput {
        reason: reason.to_owned(),
    }
    .into()
}

/// Declares the vault a test vault. Refused for the published vault, which needs none. Declaring a
/// declared vault keeps the first time.
pub fn declare(
    tx: &mut CrdtTransaction<'_>,
    published: bool,
    now_ms: i64,
) -> haex_crdt::Result<()> {
    if published {
        return Err(refuse("the published test vault needs no declaration"));
    }
    tx.execute(
        "UPDATE selftest_state_no_sync SET declared = 1, declared_at_ms = ?1 \
         WHERE id = 1 AND declared = 0",
        params![now_ms],
    )?;
    Ok(())
}

/// Notes the run that is active and the log level to go back to when it ends (R9).
pub fn mark_run_active(
    tx: &mut CrdtTransaction<'_>,
    run_id: &str,
    level_before: &str,
) -> haex_crdt::Result<()> {
    tx.execute(
        "UPDATE selftest_state_no_sync SET active_run = ?1, level_before = ?2 WHERE id = 1",
        params![run_id, level_before],
    )?;
    Ok(())
}

/// Forgets the active run and the level to go back to.
pub fn clear_active_run(tx: &mut CrdtTransaction<'_>) -> haex_crdt::Result<()> {
    tx.execute(
        "UPDATE selftest_state_no_sync SET active_run = NULL, level_before = NULL WHERE id = 1",
        params![],
    )?;
    Ok(())
}

/// Ends the declaration. Refused for the published vault: it stays a test vault (FR-009).
pub fn undeclare(tx: &mut CrdtTransaction<'_>, published: bool) -> haex_crdt::Result<()> {
    if published {
        return Err(refuse(
            "the published test vault cannot end its declaration",
        ));
    }
    tx.execute(
        "UPDATE selftest_state_no_sync SET declared = 0, declared_at_ms = NULL WHERE id = 1",
        params![],
    )?;
    Ok(())
}

/// Marks this device as a reference device, whose measurements count against their targets (R15).
pub fn set_reference(tx: &mut CrdtTransaction<'_>, on: bool) -> haex_crdt::Result<()> {
    tx.execute(
        "UPDATE selftest_state_no_sync SET reference_device = ?1 WHERE id = 1",
        params![on],
    )?;
    Ok(())
}
