//! The lifecycle of a model load: its status and runtime record, and the transitions that keep them tied to the active vault generation.

use super::ChatState;
use crate::locks::lock_or_recover;
use serde::Serialize;

/// Structured lifecycle state shared by the Workspace and Chat views.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status")]
pub enum ModelLoadStatus {
    #[serde(rename = "idle")]
    Idle {
        #[serde(rename = "vaultGeneration")]
        vault_generation: u64,
    },
    #[serde(rename = "loading")]
    Loading {
        #[serde(rename = "vaultGeneration")]
        vault_generation: u64,
        #[serde(rename = "loadId")]
        load_id: u64,
        #[serde(rename = "modelId")]
        model_id: String,
        #[serde(rename = "modelName")]
        model_name: String,
        phase: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[serde(rename = "providerName")]
        provider_name: Option<String>,
    },
    #[serde(rename = "ready")]
    Ready {
        #[serde(rename = "vaultGeneration")]
        vault_generation: u64,
        #[serde(rename = "loadId")]
        load_id: u64,
        #[serde(rename = "modelId")]
        model_id: String,
        #[serde(rename = "modelName")]
        model_name: String,
    },
    #[serde(rename = "error")]
    Error {
        #[serde(rename = "vaultGeneration")]
        vault_generation: u64,
        #[serde(rename = "loadId")]
        load_id: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[serde(rename = "modelId")]
        model_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[serde(rename = "modelName")]
        model_name: Option<String>,
        code: String,
    },
}

pub(super) struct ModelLoadRuntime {
    pub(super) vault_generation: u64,
    pub(super) next_load_id: u64,
    pub(super) status: ModelLoadStatus,
}

impl ChatState {
    /// Returns the current active-Vault generation.
    pub fn vault_generation(&self) -> u64 {
        lock_or_recover(&self.model_load).vault_generation
    }

    /// Invalidates loads belonging to the previous Vault and resets status.
    pub fn bump_vault_generation(&self) -> u64 {
        let mut runtime = lock_or_recover(&self.model_load);
        runtime.vault_generation = runtime.vault_generation.saturating_add(1);
        runtime.next_load_id = runtime.next_load_id.saturating_add(1);
        runtime.status = ModelLoadStatus::Idle {
            vault_generation: runtime.vault_generation,
        };
        runtime.vault_generation
    }

    /// Allocates a load id within the current Vault generation.
    pub fn begin_model_load(&self) -> (u64, u64) {
        let mut runtime = lock_or_recover(&self.model_load);
        runtime.next_load_id = runtime.next_load_id.saturating_add(1);
        (runtime.vault_generation, runtime.next_load_id)
    }

    pub fn set_model_loading(
        &self,
        vault_generation: u64,
        load_id: u64,
        model_id: String,
        model_name: String,
        phase: String,
        provider_name: Option<String>,
    ) -> bool {
        let mut runtime = lock_or_recover(&self.model_load);
        if runtime.vault_generation != vault_generation || runtime.next_load_id != load_id {
            return false;
        }
        runtime.status = ModelLoadStatus::Loading {
            vault_generation,
            load_id,
            model_id,
            model_name,
            phase,
            provider_name,
        };
        true
    }

    /// Publishes a loaded session and its ready status while holding the same lifecycle lock used
    /// by vault close. A close either clears this publication afterwards or invalidates it first.
    pub fn publish_model_ready_with<T>(
        &self,
        vault_generation: u64,
        load_id: u64,
        model_id: String,
        model_name: String,
        publish: impl FnOnce() -> T,
    ) -> Option<T> {
        let mut runtime = lock_or_recover(&self.model_load);
        if runtime.vault_generation != vault_generation || runtime.next_load_id != load_id {
            return None;
        }
        let result = publish();
        runtime.status = ModelLoadStatus::Ready {
            vault_generation,
            load_id,
            model_id,
            model_name,
        };
        Some(result)
    }

    pub fn set_model_ready(
        &self,
        vault_generation: u64,
        load_id: u64,
        model_id: String,
        model_name: String,
    ) -> bool {
        let mut runtime = lock_or_recover(&self.model_load);
        if runtime.vault_generation != vault_generation || runtime.next_load_id != load_id {
            return false;
        }
        runtime.status = ModelLoadStatus::Ready {
            vault_generation,
            load_id,
            model_id,
            model_name,
        };
        true
    }

    /// Publishes a loaded session and its ready status while holding the same lifecycle lock used
    /// by vault close. A close either clears this publication afterwards or invalidates it first.
    pub fn publish_model_ready_with<T>(
        &self,
        vault_generation: u64,
        load_id: u64,
        model_id: String,
        model_name: String,
        publish: impl FnOnce() -> T,
    ) -> Option<T> {
        let mut runtime = lock_or_recover(&self.model_load);
        if runtime.vault_generation != vault_generation || runtime.next_load_id != load_id {
            return None;
        }
        let result = publish();
        runtime.status = ModelLoadStatus::Ready {
            vault_generation,
            load_id,
            model_id,
            model_name,
        };
        Some(result)
    }

    pub fn set_model_error(
        &self,
        vault_generation: u64,
        load_id: u64,
        model_id: Option<String>,
        model_name: Option<String>,
        code: String,
    ) -> bool {
        let mut runtime = lock_or_recover(&self.model_load);
        if runtime.vault_generation != vault_generation || runtime.next_load_id != load_id {
            return false;
        }
        runtime.status = ModelLoadStatus::Error {
            vault_generation,
            load_id,
            model_id,
            model_name,
            code,
        };
        true
    }

    pub fn model_load_status(&self) -> ModelLoadStatus {
        lock_or_recover(&self.model_load).status.clone()
    }

    pub fn is_current_load(&self, vault_generation: u64, load_id: u64) -> bool {
        let runtime = lock_or_recover(&self.model_load);
        runtime.vault_generation == vault_generation && runtime.next_load_id == load_id
    }
}
