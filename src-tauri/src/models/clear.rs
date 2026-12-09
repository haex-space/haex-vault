//! Clearing the downloaded models from "Daten auf diesem Gerät" (spec 112 T034).
//!
//! The kind is the folder `models/`, shared by every vault of the device. It is refused while a model
//! download or import runs or a model is loaded in the chat. The download registry reserves the whole
//! store before deletion so no new download or import can start until it finishes. The chat's operation
//! slot is held too, so no model is loaded or chosen in between. The rows that describe the models are
//! untouched: with their files gone they read as not installed, as after the deletion of one model.

use std::sync::{Mutex, PoisonError};

use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::OwnedRwLockWriteGuard;

use super::cancel::{ClearGuard, DownloadRegistry};
use crate::chat::session::ChatState;
use crate::error::{HaexError, Result};
use crate::local_data::owner::Owner;

pub struct ModelsOwner<R: Runtime> {
    app: AppHandle<R>,
    /// Blocks new downloads and imports while the model folder is being removed.
    clearing: Mutex<Option<ClearGuard>>,
    /// The chat's operation slot while the deletion runs.
    slot: Mutex<Option<OwnedRwLockWriteGuard<()>>>,
}

impl<R: Runtime> ModelsOwner<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self {
            app,
            clearing: Mutex::new(None),
            slot: Mutex::new(None),
        }
    }
}

impl<R: Runtime> Owner for ModelsOwner<R> {
    fn busy(&self) -> Option<String> {
        if self.app.state::<DownloadRegistry>().any_running() {
            return Some("a model download or import is running".to_owned());
        }
        if self.app.state::<ChatState>().local_model().is_some() {
            return Some("a model is loaded in the chat; unload it first".to_owned());
        }
        None
    }

    fn before(&self) -> Result<()> {
        let clearing = self
            .app
            .state::<DownloadRegistry>()
            .try_begin_clear()
            .ok_or_else(|| HaexError::LocalDataBusy {
                kind_id: "models".to_owned(),
                reason: "a model download or import is running".to_owned(),
            })?;
        let guard = self.app.state::<ChatState>().acquire_operation()?;
        if self.app.state::<ChatState>().local_model().is_some() {
            return Err(HaexError::LocalDataBusy {
                kind_id: "models".to_owned(),
                reason: "a model is loaded in the chat; unload it first".to_owned(),
            });
        }
        *self.clearing.lock().unwrap_or_else(PoisonError::into_inner) = Some(clearing);
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(guard);
        Ok(())
    }

    fn after(&self) {
        self.slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        self.clearing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

#[cfg(test)]
#[path = "clear_tests.rs"]
mod tests;
