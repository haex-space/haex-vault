//! The model downloads that are running, so that one of them can be cancelled, and the shared gate
//! that prevents downloads or imports from starting while the model store is being cleared.
//!
//! A download registers under its model id and is handed a token; `cancel` fires the token and the
//! download stops at its next await point. The registry also tracks imports and grants an exclusive
//! clear guard only when no model activity runs.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct DownloadRegistry {
    running: Mutex<HashMap<String, CancellationToken>>,
    /// Imports from a file that run; they cannot be cancelled, only counted.
    imports: AtomicUsize,
    /// Serializes new downloads/imports with a whole-store deletion.
    clearing: Arc<Mutex<bool>>,
}

/// A running import; dropping it ends the count, however the import ends.
pub struct ImportGuard<'a>(&'a DownloadRegistry);

impl Drop for ImportGuard<'_> {
    fn drop(&mut self) {
        let _clearing = self.0.lock_clearing();
        self.0.imports.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Prevents new model downloads and imports until the model store has been cleared.
pub struct ClearGuard(Arc<Mutex<bool>>);

impl Drop for ClearGuard {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = false;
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
    pub fn begin(&self, model_id: &str) -> Option<DownloadGuard<'_>> {
        let clearing = self.lock_clearing();
        if *clearing {
            return None;
        }
        let token = CancellationToken::new();
        self.lock().insert(model_id.to_owned(), token.clone());
        Some(DownloadGuard {
            registry: self,
            model_id: model_id.to_owned(),
            token,
        })
    }

    /// Registers a download only when its key is vacant.
    pub fn try_begin(&self, model_id: &str) -> Option<DownloadGuard<'_>> {
        let clearing = self.lock_clearing();
        if *clearing {
            return None;
        }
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
    pub fn begin_import(&self) -> Option<ImportGuard<'_>> {
        let clearing = self.lock_clearing();
        if *clearing {
            return None;
        }
        self.imports.fetch_add(1, Ordering::SeqCst);
        Some(ImportGuard(self))
    }

    /// Reserves the whole model store for deletion if no download or import is active.
    pub fn try_begin_clear(&self) -> Option<ClearGuard> {
        let mut clearing = self.lock_clearing();
        if *clearing || !self.lock().is_empty() || self.imports.load(Ordering::SeqCst) > 0 {
            return None;
        }
        *clearing = true;
        Some(ClearGuard(Arc::clone(&self.clearing)))
    }

    /// Whether any download or import runs.
    pub fn any_running(&self) -> bool {
        !self.lock().is_empty() || self.imports.load(Ordering::SeqCst) > 0
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, CancellationToken>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_clearing(&self) -> MutexGuard<'_, bool> {
        self.clearing.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl DownloadGuard<'_> {
    pub fn token(&self) -> &CancellationToken {
        &self.token
    }
}

impl Drop for DownloadGuard<'_> {
    fn drop(&mut self) {
        let _clearing = self.registry.lock_clearing();
        self.registry.lock().remove(&self.model_id);
    }
}

#[cfg(test)]
#[path = "cancel_tests.rs"]
mod tests;
