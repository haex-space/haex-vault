//! The seal: what makes a message unreadable to the relay and names its sender (contracts/seams.md).
//! Production gets a gift-wrap seal built from `sync::gift_wrap`, later the Olm ratchet of ADR 0026
//! (research R4); the core only knows this trait.

/// A device's public key, as the seal names a party.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerKey(pub [u8; 32]);

/// A sealed message that was opened: who sealed it and what it held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub from: PeerKey,
    pub plaintext: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SealError {
    #[error("the sealed message would be larger than the limit")]
    TooLarge,
    #[error("the message was not sealed to this party")]
    NotForMe,
    #[error("the sealed message is damaged")]
    Corrupt,
}

/// One party's way of sealing to others and opening what was sealed to it.
pub trait Seal: Send + Sync {
    /// Seals `plaintext` to `to`; fails with `TooLarge` when the result would pass
    /// `MAX_SEALED_BYTES`.
    fn seal(&self, to: &PeerKey, plaintext: &[u8], now_ms: i64) -> Result<Vec<u8>, SealError>;

    /// Opens a message sealed to this party. Fails on a changed byte and on a message sealed to
    /// someone else.
    fn open(&self, sealed: &[u8]) -> Result<Opened, SealError>;
}
