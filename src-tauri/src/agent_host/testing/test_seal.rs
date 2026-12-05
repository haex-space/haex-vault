//! A seal for tests, with the properties the core relies on and none of the secrecy (contracts/
//! seams.md): the relay cannot read the plaintext, `open` names the sender, a changed byte fails,
//! a message for someone else fails. The key stream is derived from the two public keys, so
//! anyone can read what it seals. It must never leave tests.

use sha2::{Digest, Sha256};

use crate::agent_host::protocol::limits::MAX_SEALED_BYTES;
use crate::agent_host::protocol::seal::{Opened, PeerKey, Seal, SealError};

const MAGIC: u8 = 0xA5;
/// The bytes around the plaintext: magic, recipient, sender, tag.
pub(crate) const OVERHEAD: usize = 1 + 32 + 32 + 32;

pub(crate) struct TestSeal {
    me: PeerKey,
}

impl TestSeal {
    pub(crate) fn new(me: PeerKey) -> Self {
        Self { me }
    }
}

/// XORs `data` with a key stream of SHA-256 blocks over the two keys; the same call undoes it.
fn apply_key_stream(to: &PeerKey, from: &PeerKey, data: &mut [u8]) {
    for (block, chunk) in (0u32..).zip(data.chunks_mut(32)) {
        let mut hash = Sha256::new();
        hash.update(b"agent-host test seal");
        hash.update(to.0);
        hash.update(from.0);
        hash.update(block.to_be_bytes());
        let pad: [u8; 32] = hash.finalize().into();
        for (byte, pad_byte) in chunk.iter_mut().zip(pad) {
            *byte ^= pad_byte;
        }
    }
}

/// A tag over both keys and the ciphertext: a changed byte anywhere breaks it.
fn tag(to: &PeerKey, from: &PeerKey, ciphertext: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"agent-host test seal tag");
    hash.update(to.0);
    hash.update(from.0);
    hash.update(ciphertext);
    hash.finalize().into()
}

fn key_at(bytes: &[u8], start: usize) -> Result<PeerKey, SealError> {
    bytes
        .get(start..start + 32)
        .and_then(|b| <[u8; 32]>::try_from(b).ok())
        .map(PeerKey)
        .ok_or(SealError::Corrupt)
}

impl Seal for TestSeal {
    fn seal(&self, to: &PeerKey, plaintext: &[u8], _now_ms: i64) -> Result<Vec<u8>, SealError> {
        if OVERHEAD + plaintext.len() > MAX_SEALED_BYTES {
            return Err(SealError::TooLarge);
        }
        let mut sealed = Vec::with_capacity(OVERHEAD + plaintext.len());
        sealed.push(MAGIC);
        sealed.extend_from_slice(&to.0);
        sealed.extend_from_slice(&self.me.0);
        let start = sealed.len();
        sealed.extend_from_slice(plaintext);
        apply_key_stream(to, &self.me, &mut sealed[start..]);
        let tag = tag(to, &self.me, &sealed[start..]);
        sealed.extend_from_slice(&tag);
        Ok(sealed)
    }

    fn open(&self, sealed: &[u8]) -> Result<Opened, SealError> {
        if sealed.len() > MAX_SEALED_BYTES {
            return Err(SealError::TooLarge);
        }
        if sealed.len() < OVERHEAD || sealed[0] != MAGIC {
            return Err(SealError::Corrupt);
        }
        let to = key_at(sealed, 1)?;
        let from = key_at(sealed, 33)?;
        if to != self.me {
            return Err(SealError::NotForMe);
        }
        let (ciphertext, found) = sealed[65..].split_at(sealed.len() - OVERHEAD);
        if tag(&to, &from, ciphertext) != found {
            return Err(SealError::Corrupt);
        }
        let mut plaintext = ciphertext.to_vec();
        apply_key_stream(&to, &from, &mut plaintext);
        Ok(Opened { from, plaintext })
    }
}

#[cfg(test)]
#[path = "test_seal_tests.rs"]
mod tests;
