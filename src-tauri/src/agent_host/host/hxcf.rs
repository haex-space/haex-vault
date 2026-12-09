//! The writer of the chat's encrypted file format `HXCF` v1 (spec 072, `contracts/blossom.md`), so
//! that a controller reads an output file with the chat's own reader (research R13). It is code of
//! its own because the host core imports nothing of the app (research R1); a test compares its bytes
//! with the chat's writer.
//!
//! ```text
//! magic "HXCF" | version u8 = 1 | segment_size u32 BE | nonce_prefix [u8; 8]
//! segment_0 … segment_n   each AES-256-GCM(key, nonce = prefix ‖ u32 BE index,
//!                                          aad = "HXCF1" ‖ u8 last_flag)
//! ```

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use sha2::{Digest, Sha256};

use super::store::StoreError;

const MAGIC: &[u8; 4] = b"HXCF";
const VERSION: u8 = 1;
/// Plaintext bytes per segment.
const SEGMENT: usize = 1024 * 1024;

/// The secret of one file: the AES key, which travels in the result, and the nonce prefix, which is
/// in the file's header. Both are kept with the output so that an upload can be redone into the
/// same bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct FileKey {
    pub key: [u8; 32],
    pub nonce_prefix: [u8; 8],
}

impl std::fmt::Debug for FileKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FileKey(..)")
    }
}

impl FileKey {
    /// A fresh random key and nonce prefix.
    pub fn generate() -> Result<Self, StoreError> {
        let mut key = [0; 32];
        let mut nonce_prefix = [0; 8];
        getrandom::fill(&mut key)
            .map_err(|_| StoreError::Corrupt("no randomness for a file key"))?;
        getrandom::fill(&mut nonce_prefix)
            .map_err(|_| StoreError::Corrupt("no randomness for a file key"))?;
        Ok(Self { key, nonce_prefix })
    }

    /// The 40 stored bytes: the key, then the nonce prefix (data-model.md, `outputs.file_key`).
    pub fn to_bytes(&self) -> Vec<u8> {
        [self.key.as_slice(), self.nonce_prefix.as_slice()].concat()
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, StoreError> {
        let bad = || StoreError::Corrupt("a stored file key has the wrong length");
        if bytes.len() != 40 {
            return Err(bad());
        }
        let key = bytes[..32].try_into().map_err(|_| bad())?;
        let nonce_prefix = bytes[32..].try_into().map_err(|_| bad())?;
        Ok(Self { key, nonce_prefix })
    }
}

/// `plaintext` as an HXCF v1 file. The same key gives the same bytes every time. An empty
/// plaintext is one empty last segment.
pub fn encrypt(file: &FileKey, plaintext: &[u8]) -> Result<Vec<u8>, StoreError> {
    let cipher = Aes256Gcm::new(&file.key.into());
    let segment_size = u32::try_from(SEGMENT).map_err(|_| StoreError::Corrupt("segment size"))?;
    let segments = plaintext.len().div_ceil(SEGMENT).max(1);
    let mut out = Vec::with_capacity(17 + plaintext.len() + 16 * segments);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&segment_size.to_be_bytes());
    out.extend_from_slice(&file.nonce_prefix);
    for index in 0..segments {
        let start = index * SEGMENT;
        let part = &plaintext[start..plaintext.len().min(start + SEGMENT)];
        let last = index + 1 == segments;
        let mut nonce = [0u8; 12];
        nonce[..8].copy_from_slice(&file.nonce_prefix);
        let number = u32::try_from(index).map_err(|_| StoreError::Corrupt("too many segments"))?;
        nonce[8..].copy_from_slice(&number.to_be_bytes());
        let mut aad = *b"HXCF1\0";
        aad[5] = u8::from(last);
        let sealed = cipher
            .encrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: part,
                    aad: &aad,
                },
            )
            .map_err(|_| StoreError::Corrupt("a segment could not be encrypted"))?;
        out.extend(sealed);
    }
    Ok(out)
}

/// SHA-256 in lower-case hex, the form of the chat and of Blossom.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Lower-case hex.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}
