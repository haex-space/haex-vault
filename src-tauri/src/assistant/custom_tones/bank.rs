//! The sounds of the tones assigned on this device, kept ready to play and refreshed when the assignment changes.

use super::super::tones::ToneId;
use super::{decode_stored, parse_assigned, sound_of, Sound, PREF_CUSTOM};
use crate::error::Result;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::preferences::{self, PrefScope};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tauri::{AppHandle, Manager, Runtime, State};
use uuid::Uuid;

/// The sounds of the tones assigned on this device, ready for `tones::play`.
#[derive(Default)]
pub struct ToneBank {
    pub(super) sounds: RwLock<HashMap<ToneId, Arc<Sound>>>,
}

impl ToneBank {
    /// The own sound for `tone`, if one is assigned and exists.
    pub fn get(&self, tone: ToneId) -> Option<Arc<Sound>> {
        self.sounds
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&tone)
            .cloned()
    }

    pub(super) fn replace(&self, sounds: HashMap<ToneId, Arc<Sound>>) {
        *self.sounds.write().unwrap_or_else(|e| e.into_inner()) = sounds;
    }

    /// Forgets every sound (the vault closed).
    pub fn clear(&self) {
        self.replace(HashMap::new());
    }
}

/// Reads this device's assignment and the assigned sounds into the [`ToneBank`].
pub async fn refresh_bank<R: Runtime>(app: &AppHandle<R>) -> Result<()> {
    let state = app.state::<AppState>();
    let (assigned, _) = read_assigned(app, &state).await?;
    let db = active_database(&state)?;
    let ids: Vec<(ToneId, Uuid)> = assigned.into_iter().collect();
    let stored = db
        .read(move |r| {
            let mut found = Vec::new();
            for (tone, id) in ids {
                if let Some(wav) = sound_of(r, id)? {
                    found.push((tone, wav));
                }
            }
            Ok::<_, haex_crdt::Error>(found)
        })
        .await?;
    let sounds = stored
        .into_iter()
        .filter_map(|(tone, wav)| Some((tone, Arc::new(decode_stored(&wav).ok()?))))
        .collect();
    app.state::<ToneBank>().replace(sounds);
    Ok(())
}

/// Loads and follows the assigned tones for the vault session that just opened. Assignments are
/// device preferences and sounds are synced vault rows, so either table can change on another
/// device while this vault is open. Forget the cached audio as soon as the vault closes.
pub fn start_bank_feed<R: Runtime>(app: &AppHandle<R>, state: &AppState) {
    if app.try_state::<ToneBank>().is_none() {
        return;
    }
    let changes = state.vault_changes().subscribe();
    let token = state.gate().token();
    let gate = state.gate().clone();
    let app = app.clone();
    if let Err(error) = gate.spawn(async move {
        if let Err(error) = refresh_bank(&app).await {
            log::warn!("assistant tones: could not load assigned tones: {error}");
        }
        let mut changes = changes;
        loop {
            tokio::select! {
                () = token.cancelled() => {
                    if let Some(bank) = app.try_state::<ToneBank>() {
                        bank.clear();
                    }
                    return;
                }
                event = changes.recv() => match event {
                    Ok(tables) if tables.iter().any(|table| {
                        table == "haex_assistant_tones" || table == "preferences"
                    }) => {
                        if let Err(error) = refresh_bank(&app).await {
                            log::warn!("assistant tones: could not refresh assigned tones: {error}");
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        // We may have skipped an assignment or tone write.
                        if let Err(error) = refresh_bank(&app).await {
                            log::warn!("assistant tones: could not refresh assigned tones: {error}");
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                }
            }
        }
    }) {
        log::warn!("assistant tones: the tone feed did not start: {error}");
    }
}

pub(super) async fn read_assigned<R: Runtime>(
    app: &AppHandle<R>,
    state: &State<'_, AppState>,
) -> Result<(HashMap<ToneId, Uuid>, PrefScope)> {
    let db = active_database(state)?;
    let device = crate::device::commands::resolve_vault_device_uuid(app, &db).await?;
    let scope = PrefScope::Device(device);
    let value = db
        .read(move |r| preferences::get(r, scope, PREF_CUSTOM))
        .await?;
    Ok((parse_assigned(value.as_deref()), scope))
}
