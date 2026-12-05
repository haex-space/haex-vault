//! What a receiver accepts of an envelope's times (contracts/protocol.md, "Envelope" and
//! "Validity"). A pure function of the envelope, the time and the policy: it keeps no state, so
//! replay protection after a clock that jumped back is the nonce store's (tasks T017, T048).

use super::envelope::{Class, Envelope, MessageType, Reason};
use super::limits::{
    COMMAND_VALIDITY_MS, DEFAULT_SKEW_TOLERANCE_MS, DEFAULT_START_VALIDITY_MS, EVENT_VALIDITY_MS,
};

/// What the person can set at the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// The longest a `start` command may be valid.
    pub start_validity_ms: i64,
    /// How far two devices' clocks may differ.
    pub skew_tolerance_ms: i64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            start_validity_ms: DEFAULT_START_VALIDITY_MS,
            skew_tolerance_ms: DEFAULT_SKEW_TOLERANCE_MS,
        }
    }
}

/// The longest a message of this type may be valid.
pub fn max_validity_ms(kind: MessageType, policy: &Policy) -> i64 {
    match (kind, kind.class()) {
        (MessageType::Start, _) => policy.start_validity_ms,
        (_, Class::Command) => COMMAND_VALIDITY_MS,
        (_, Class::Event | Class::Result) => EVENT_VALIDITY_MS,
    }
}

/// Whether a parseable envelope of this type is valid at `now_ms`. The checks run in the order
/// `clockSkew`, `expired`, `validityTooLong`.
pub fn check(
    envelope: &Envelope,
    kind: MessageType,
    now_ms: i64,
    policy: &Policy,
) -> Result<(), Reason> {
    let tolerance = policy.skew_tolerance_ms;
    if envelope.issued_at > now_ms.saturating_add(tolerance) {
        return Err(Reason::ClockSkew);
    }
    if envelope.expires_at < now_ms.saturating_sub(tolerance) {
        return Err(Reason::Expired);
    }
    if envelope.validity_ms() > max_validity_ms(kind, policy) {
        return Err(Reason::ValidityTooLong);
    }
    Ok(())
}

#[cfg(test)]
#[path = "validity_tests.rs"]
mod tests;
