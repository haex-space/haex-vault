//! Whether a run may start in this vault (spec 111 R1, FR-002, FR-006): decided before anything
//! else is read, from developer mode and the one declaration row.
//!
//! The published test vault joins with stage B; until then a vault is a test vault only when the
//! person declared it.

use super::declaration::read_state;
use crate::storage::query::Query;

/// Why a run may not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    DeveloperModeOff,
    /// Neither the published test vault nor declared by the person.
    NotATestVault,
}

/// The answer of the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eligibility {
    /// The person declared this vault a test vault.
    Declared,
    Refused(Refusal),
}

/// The gate. With developer mode off nothing is read at all.
pub fn check(q: &mut impl Query, developer_mode: bool) -> haex_crdt::Result<Eligibility> {
    if !developer_mode {
        return Ok(Eligibility::Refused(Refusal::DeveloperModeOff));
    }
    if read_state(q)?.declared {
        return Ok(Eligibility::Declared);
    }
    Ok(Eligibility::Refused(Refusal::NotATestVault))
}
