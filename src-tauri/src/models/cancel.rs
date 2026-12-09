//! The model downloads that are running, so that one of them can be cancelled.
//!
//! A download registers under its model id and is handed a token; `cancel` fires the token and the
//! download stops at its next await point. Downloads hold the chat's operation slot, so at most one
//! runs at a time and the id is only a name for the settings view to cancel by.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct DownloadRegistry {
    running: Mutex<HashMap<String, CancellationToken>>,
    /// Imports from a file that run; they cannot be cancelled, only counted.
    imports: AtomicUsize,
}

/// A running import; dropping it ends the count, however the import ends.
pub struct ImportGuard<'a>(&'a DownloadRegistry);

impl Drop for ImportGuard<'_> {
    fn drop(&mut self) {
        self.0.imports.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A registered download; dropping it removes the registration, however the download ends.
pub struct DownloadGuard<'a> {
    registry: &'a DownloadRegistry,
    model_id: String,
    token: CancellationToken,
}

impl DownloadRegistry {
    /// Registers the download of `model_id`.
    pub fn begin(&self, model_id: &str) -> DownloadGuard<'_> {
        let token = CancellationToken::new();
        self.lock().insert(model_id.to_owned(), token.clone());
        DownloadGuard {
            registry: self,
            model_id: model_id.to_owned(),
            token,
        }
    }

    /// Registers a download only when its key is vacant.
    pub fn try_begin(&self, model_id: &str) -> Option<DownloadGuard<'_>> {
        let mut running = self.lock();
        if running.contains_key(model_id) {
            return None;
        }
        let token = CancellationToken::new();
        running.insert(model_id.to_owned(), token.clone());
        Some(DownloadGuard {
            registry: self,
            model_id: model_id.to_owned(),
            token,
        })
    }

    /// Cancels the running download of `model_id`; `false` when none runs.
    pub fn cancel(&self, model_id: &str) -> bool {
        match self.lock().get(model_id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    }

    /// Whether a download registered under `model_id` runs.
    pub fn is_running(&self, model_id: &str) -> bool {
        self.lock().contains_key(model_id)
    }

    /// Counts an import from a file, so a deletion of the models can tell that one runs.
    pub fn begin_import(&self) -> ImportGuard<'_> {
        self.imports.fetch_add(1, Ordering::SeqCst);
        ImportGuard(self)
    }

    /// Whether any download or import runs.
    pub fn any_running(&self) -> bool {
        !self.lock().is_empty() || self.imports.load(Ordering::SeqCst) > 0
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, CancellationToken>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl DownloadGuard<'_> {
    pub fn token(&self) -> &CancellationToken {
        &self.token
    }
}

impl Drop for DownloadGuard<'_> {
    fn drop(&mut self) {
        self.registry.lock().remove(&self.model_id);
    }
}

#[cfg(test)]
#[path = "cancel_tests.rs"]
mod tests;
