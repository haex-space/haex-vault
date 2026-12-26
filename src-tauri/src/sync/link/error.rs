//! Why a link ends without linking.

use crate::sync::link::wire::AbortReason;

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    /// The other side's proof of the code did not verify, or came from an
    /// endpoint other than the connection's.
    #[error("the proof of the link code does not verify")]
    BadProof,
    /// The two sides' versions differ (FR-029).
    #[error("the versions of the two devices differ")]
    Incompatible,
    /// This device holds no vault secret, so it cannot add devices.
    #[error("this device is not a main device")]
    NotMainDevice,
    /// The other side ended the link on purpose.
    #[error("the other device ended the link: {0:?}")]
    Aborted(AbortReason),
    /// The user on the main device declined.
    #[error("the link was declined")]
    Declined,
    #[error("link protocol violation: {0}")]
    Protocol(&'static str),
    #[error("the new device list does not check out: {0}")]
    List(String),
    #[error(transparent)]
    Wire(#[from] crate::sync::wire::WireError),
    #[error(transparent)]
    Crdt(#[from] haex_crdt::Error),
    #[error(transparent)]
    Inbound(#[from] crate::sync::inbound::InboundError),
    #[error("a database task failed: {0}")]
    Join(#[from] tokio::task::JoinError),
    /// The main device closed the continuation without an answer: it does not know the link, the
    /// proof did not check, or it is not willing now (spec 106 FR-013). One outcome for all.
    #[error("the main device did not accept the continuation")]
    Refused,
    /// A continuation of this link still runs here; the new device tries again without counting
    /// it as a refusal.
    #[error("a continuation of this link is already running")]
    Busy,
    /// The new vault could not be marked as resumable before pages were transferred.
    #[error("could not mark the new vault as paused: {0}")]
    PauseMarker(String),
    #[error("the link ran out of time")]
    TimedOut,
}
