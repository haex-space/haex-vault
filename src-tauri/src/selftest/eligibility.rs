//! Whether a run may start in this vault (spec 111 R1, FR-002, FR-006): decided before anything
//! else is read, from developer mode and the one declaration row.
//!
//! A vault is a test vault when it is the published one (by identity and content, see
//! [`super::published`]) or when the person declared it.

use super::declaration::read_state;
use super::published::{self, Expected, PUBLISHED};
use crate::storage::query::Query;

/// Why a run may not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    DeveloperModeOff,
    /// The published-vault identity check has not finished for this session.
    ClassificationPending,
    /// Neither the published test vault nor declared by the person.
    NotATestVault,
}

/// The answer of the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eligibility {
    /// The published test vault: a test vault by what it is, whatever the declaration says.
    Published,
    /// The person declared this vault a test vault.
    Declared,
    Refused(Refusal),
}

/// The gate. With developer mode off nothing is read at all.
pub fn check(q: &mut impl Query, developer_mode: bool) -> haex_crdt::Result<Eligibility> {
    check_with(q, developer_mode, PUBLISHED)
}

/// [`check`] against other fingerprints of the published vault; the tests build vaults of their own.
/// A vault that carries the identity but other content is not the published one and is judged as
/// any vault: eligible only when declared.
pub fn check_with(
    q: &mut impl Query,
    developer_mode: bool,
    expected: Expected<'_>,
) -> haex_crdt::Result<Eligibility> {
    let published = published::matches(q, expected)?;
    check_session(q, developer_mode, published, true)
}

/// Checks eligibility against the classification fixed at this vault session's unlock.
/// Services and the UI use this snapshot so a transient fingerprint read error cannot leave the
/// session unrestricted while a later self-test read reports it as published.
pub fn check_session(
    q: &mut impl Query,
    developer_mode: bool,
    published: bool,
    classification_complete: bool,
) -> haex_crdt::Result<Eligibility> {
    if !developer_mode {
        return Ok(Eligibility::Refused(Refusal::DeveloperModeOff));
    }
    if published {
        return Ok(Eligibility::Published);
    }
    if !classification_complete {
        return Ok(Eligibility::Refused(Refusal::ClassificationPending));
    }
    if read_state(q)?.declared {
        return Ok(Eligibility::Declared);
    }
    Ok(Eligibility::Refused(Refusal::NotATestVault))
}
