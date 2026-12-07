//! What only the tests need of `inbound`: helpers that are no part of the app.

use super::*;

impl Inbox {
    /// An inbox with a parking limit of `bytes` per extension.
    pub fn with_park_limit(bytes: usize) -> Self {
        Self {
            park_limit: Some(bytes),
            ..Self::default()
        }
    }
}
