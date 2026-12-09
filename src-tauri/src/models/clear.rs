//! Clearing the downloaded models from "Daten auf diesem Gerät" (spec 112 T034).
//!
//! The kind is the folder `models/`, shared by every vault of the device. It is refused while a model
//! download or import runs or a model is loaded in the chat, and the chat's operation slot is held
//! from before the folder goes until after, so no model is loaded or chosen in between. Downloads and
//! imports hold no such slot (#837): one that starts during the deletion itself is not stopped. The
//! rows that describe the models are untouched: with their files gone they read as not installed, as
//! after the deletion of one model.

use std::sync::{Mutex, PoisonError};

use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::OwnedRwLockWriteGuard;

use super::cancel::DownloadRegistry;
use crate::chat::session::ChatState;
use crate::error::Result;
use crate::local_data::owner::Owner;

pub struct ModelsOwner<R: Runtime> {
    app: AppHandle<R>,
    /// The chat's operation slot while the deletion runs.
    slot: Mutex<Option<OwnedRwLockWriteGuard<()>>>,
}

impl<R: Runtime> ModelsOwner<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self {
            app,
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
        let guard = self.app.state::<ChatState>().acquire_operation()?;
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(guard);
        Ok(())
    }

    fn after(&self) {
        self.slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

#[cfg(test)]
#[path = "clear_tests.rs"]
mod tests;
