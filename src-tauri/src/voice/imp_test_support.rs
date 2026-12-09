//! What only the tests need of `imp`: helpers that are no part of the app.

use super::*;

impl VoiceState {
    /// Test-only: whether the STT adapter cache currently holds a
    /// loaded instance.
    pub(crate) async fn has_cached_stt_adapter(&self) -> bool {
        self.adapter.lock().await.is_some()
    }
}
