//! What only the tests need of `blossom`: helpers that are no part of the app.

use sha2::{Digest, Sha256};

use super::*;
use crate::sync::keys::hex;

impl Server {
    /// The same server with another patience, for the tests.
    pub fn with_patience(mut self, patience: Patience) -> Self {
        self.patience = patience;
        self
    }
}

impl UploadBody {
    /// A blob that is in memory.
    pub fn whole(blob: Vec<u8>) -> Self {
        Self {
            sha256: hex(&Sha256::digest(&blob)),
            size: blob.len() as u64,
            chunks: Box::pin(futures::stream::once(async move { Ok(blob) })),
        }
    }
}
