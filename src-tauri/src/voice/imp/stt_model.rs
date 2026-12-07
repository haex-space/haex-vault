//! Which speech recognition model this device uses: the stored choice, the catalog entry it names and the adapter loaded from it.

use super::VoiceState;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// Device-scoped preference naming which STT catalog tier is active
/// (spec 010). Missing/empty/unknown-id all fall back to the smallest
/// built-in tier — see [`resolve_stt_catalog_entry`].
pub(super) const STT_MODEL_PREF_KEY: &str = "voice.stt_model_id";

/// Reads this device's [`STT_MODEL_PREF_KEY`] from the active vault.
/// Missing preferences return `Ok(None)`; infrastructure failures retain
/// their cause so a broken active-vault/device lookup is diagnosable.
pub(super) async fn read_stt_model_pref(
    app: &AppHandle,
) -> std::result::Result<Option<String>, crate::stt::SttError> {
    let state = app.state::<crate::state::AppState>();
    let db = crate::state_utils::active_database(&state).map_err(|e| {
        crate::stt::SttError::LocalUnavailable {
            reason: format!("resolve active vault for STT preference: {e}"),
        }
    })?;
    let device_uuid = crate::device::commands::resolve_vault_device_uuid(app, &db)
        .await
        .map_err(|e| crate::stt::SttError::LocalUnavailable {
            reason: format!("resolve device for STT preference: {e}"),
        })?;
    let scope = crate::storage::preferences::PrefScope::Device(device_uuid);
    let key = STT_MODEL_PREF_KEY.to_string();
    db.read(move |r| crate::storage::preferences::get(r, scope, &key))
        .await
        .map_err(|e| crate::stt::SttError::LocalUnavailable {
            reason: format!("read STT preference: {e}"),
        })
}

/// Resolves a raw preference read (possibly missing/empty/unknown) to
/// the STT catalog entry it should mean, falling back to the device's
/// default (`stt::catalog::default_entry`). Pure/`AppHandle`-free on
/// purpose, split out from [`resolve_stt_catalog_entry`] so the fallback
/// rules are directly unit-testable (`voice_tests.rs`) without a Tauri
/// `AppHandle` — this codebase has no mocking convention for that type.
pub(crate) fn resolve_stt_catalog_entry_from_pref(
    pref: Option<String>,
    presets: crate::platform::ModelPresets,
) -> std::result::Result<&'static crate::stt::catalog::SttCatalogEntry, crate::stt::SttError> {
    match pref.filter(|id| !id.is_empty()) {
        Some(id) => match crate::stt::catalog::get(&id)? {
            Some(entry) if entry.engine == crate::stt::catalog::SttEngine::SherpaParakeet => {
                Ok(entry)
            }
            Some(_) => crate::stt::catalog::default_entry(presets),
            None => crate::stt::catalog::default_entry(presets),
        },
        None => crate::stt::catalog::default_entry(presets),
    }
}

/// Resolves the active STT catalog entry for this device: the
/// [`STT_MODEL_PREF_KEY`] preference if it names a known catalog
/// entry, otherwise the device's default.
pub(crate) async fn resolve_stt_catalog_entry(
    app: &AppHandle,
) -> std::result::Result<&'static crate::stt::catalog::SttCatalogEntry, crate::stt::SttError> {
    resolve_stt_catalog_entry_from_pref(
        read_stt_model_pref(app).await?,
        crate::platform::capabilities().model_presets,
    )
}

/// Loads the selected local model on first use and keeps it warm
/// (`voice.adapter`) — reloading it per transcription would blow
/// SC-001's 5-second budget. The catalog entry's engine decides which
/// adapter loads (spec 066 T134).
pub(super) async fn resolve_local_adapter(
    app: &AppHandle,
    voice: &VoiceState,
) -> std::result::Result<Arc<dyn crate::stt::SttAdapter>, crate::stt::SttError> {
    let mut guard = voice.adapter.lock().await;
    if let Some(adapter) = guard.as_ref() {
        return Ok(Arc::clone(adapter));
    }
    let entry = resolve_stt_catalog_entry(app).await?;
    let adapter: Arc<dyn crate::stt::SttAdapter> =
        Arc::new(crate::stt::sherpa::ParakeetAdapter::load(app, entry).await?);
    *guard = Some(Arc::clone(&adapter));
    Ok(adapter)
}
