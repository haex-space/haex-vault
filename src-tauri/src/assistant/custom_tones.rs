//! The user's own tones (spec 066 FR-045a, data-model.md "Eigene Töne", T157, T158).
//!
//! A tone is imported once from an audio file (MP3, WAV, OGG, FLAC, M4A, read with symphonia):
//! mixed to mono, trimmed of silence at both ends, held to [`MAX_DURATION`], its peak matched to
//! the built-in tones, and stored as a 16-bit mono WAV in `haex_assistant_tones`. The original
//! file is not kept. The table syncs, so every device can choose the tone; which tone sounds for
//! which occasion is the device preference [`PREF_CUSTOM`]. A tone that is gone (deleted on
//! another device) leaves the built-in one in its place.
//!
//! [`ToneBank`] holds the sounds of the tones assigned on this device, so `tones::play` can use
//! them without a database read; [`refresh_bank`] fills it after every change.

use std::collections::HashMap;
use std::time::Duration;

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::files::picked::{self, PickedFile};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::preferences::{self, PrefScope};
use crate::storage::query::Query;

use super::tones::ToneId;

mod bank;
mod sound;

use bank::read_assigned;
pub use bank::{refresh_bank, start_bank_feed, ToneBank};
pub use sound::{decode, decode_stored, encode_wav, prepare, Sound};

/// Device preference: which own tone sounds for which occasion, JSON `{ToneId: id}`; a missing
/// occasion uses the built-in tone (data-model.md).
pub const PREF_CUSTOM: &str = "assistant.tones.custom";
/// The largest file an import reads.
pub const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// The longest own tone after trimming silence (FR-045a).
pub const MAX_DURATION: Duration = Duration::from_secs(3);
/// "Working" repeats every two seconds, so its own tone may last one (FR-045a).
pub const MAX_WORKING_DURATION: Duration = Duration::from_secs(1);
/// The peak of every own tone: that of the built-in ones, so the tone volume treats them alike.
pub const TARGET_PEAK: f32 = 0.45;
/// Stored sounds have at most this rate.
pub const MAX_RATE: u32 = 48_000;
/// A sample below this counts as silence when trimming (about −50 dBFS).
const SILENCE: f32 = 0.003;
/// How much audio an import decodes at most; anything longer is too long anyway once it carries
/// sound past the first three seconds.
const MAX_DECODE: Duration = Duration::from_secs(30);
/// Fades at both ends after trimming, so a cut never clicks.
const FADE: Duration = Duration::from_millis(5);

/// Why an import was refused (`assistant_tone_import`, contracts/tauri-commands.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportProblem {
    /// No audio this build can read.
    Unsupported,
    /// Only silence.
    Silent,
    /// Longer than [`MAX_DURATION`] after trimming.
    TooLong,
}

impl ImportProblem {
    fn as_str(self) -> &'static str {
        match self {
            Self::Unsupported => "unsupported",
            Self::Silent => "silent",
            Self::TooLong => "tooLong",
        }
    }
}

impl From<ImportProblem> for HaexError {
    fn from(problem: ImportProblem) -> Self {
        HaexError::InvalidInput {
            reason: problem.as_str().to_owned(),
        }
    }
}

/// One own tone as the settings page lists it (`CustomTone` of contracts/tauri-commands.md).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomTone {
    pub id: Uuid,
    pub name: String,
    pub duration_ms: i64,
}

/// Stores a prepared sound as a new tone.
pub fn insert(
    tx: &mut CrdtTransaction<'_>,
    name: &str,
    sound: &Sound,
    now: i64,
) -> haex_crdt::Result<CustomTone> {
    let wav = encode_wav(sound);
    let tone = CustomTone {
        id: Uuid::new_v4(),
        name: name.to_owned(),
        duration_ms: sound.duration().as_millis() as i64,
    };
    let sha = crate::file_sync::place_device::hex(&Sha256::digest(&wav));
    tx.execute(
        "INSERT INTO haex_assistant_tones \
           (id, name, duration_ms, sample_rate, sha256, sound, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            tone.id.to_string(),
            tone.name,
            tone.duration_ms,
            sound.sample_rate,
            sha,
            wav,
            now
        ],
    )?;
    Ok(tone)
}

/// Every own tone, by name.
pub fn list(q: &mut impl Query) -> haex_crdt::Result<Vec<CustomTone>> {
    q.query_map(
        "SELECT id, name, duration_ms FROM haex_assistant_tones ORDER BY name COLLATE NOCASE, id",
        &[],
        |row| {
            Ok(CustomTone {
                id: crate::storage::uuid::from_row(row, 0)?,
                name: row.get(1)?,
                duration_ms: row.get(2)?,
            })
        },
    )
}

/// The stored WAV of a tone, if it exists.
pub fn sound_of(q: &mut impl Query, id: Uuid) -> haex_crdt::Result<Option<Vec<u8>>> {
    q.query_row(
        "SELECT sound FROM haex_assistant_tones WHERE id = ?1",
        params![id.to_string()],
        |row| row.get(0),
    )
}

/// Deletes a tone everywhere. Returns whether it existed.
pub fn delete(tx: &mut CrdtTransaction<'_>, id: Uuid) -> haex_crdt::Result<bool> {
    Ok(tx.execute(
        "DELETE FROM haex_assistant_tones WHERE id = ?1",
        params![id.to_string()],
    )? > 0)
}

/// Reads [`PREF_CUSTOM`]; anything unreadable counts as "all built-in", unknown occasions and
/// ids are dropped.
pub fn parse_assigned(value: Option<&str>) -> HashMap<ToneId, Uuid> {
    let Some(value) = value else {
        return HashMap::new();
    };
    let Ok(map) = serde_json::from_str::<HashMap<String, String>>(value) else {
        return HashMap::new();
    };
    map.into_iter()
        .filter_map(|(tone, id)| {
            let tone = serde_json::from_value::<ToneId>(serde_json::Value::String(tone)).ok()?;
            Some((tone, Uuid::parse_str(&id).ok()?))
        })
        .collect()
}

/// [`PREF_CUSTOM`] for `assigned`, with the occasions in a stable order.
pub fn format_assigned(assigned: &HashMap<ToneId, Uuid>) -> String {
    let ordered: std::collections::BTreeMap<String, String> = assigned
        .iter()
        .filter_map(|(tone, id)| {
            let name = serde_json::to_value(tone).ok()?.as_str()?.to_owned();
            Some((name, id.to_string()))
        })
        .collect();
    serde_json::to_string(&ordered).unwrap_or_else(|_| "{}".to_owned())
}

/// `assistant_tones_list` answer.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TonesOverview {
    pub custom: Vec<CustomTone>,
    /// Occasions with an own tone that still exists on this device's view of the vault.
    pub assigned: HashMap<ToneId, Uuid>,
}

#[tauri::command]
pub async fn assistant_tones_list(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TonesOverview> {
    let (mut assigned, _) = read_assigned(&app, &state).await?;
    let db = active_database(&state)?;
    let custom = db.read(|r| list(r)).await?;
    assigned.retain(|_, id| custom.iter().any(|t| t.id == *id));
    Ok(TonesOverview { custom, assigned })
}

/// Imports the chosen file as a new own tone (not yet assigned to anything).
#[tauri::command]
pub async fn assistant_tone_import(
    app: AppHandle,
    state: State<'_, AppState>,
    file: PickedFile,
) -> Result<CustomTone> {
    let name = picked::display_name(&app, &file);
    let bytes = picked::read(&app, &file, MAX_FILE_BYTES)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(HaexError::InvalidInput {
            reason: "tooLarge".into(),
        });
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem.to_owned(), Some(ext.to_ascii_lowercase())),
        _ => (name.clone(), None),
    };
    let sound = state
        .gate()
        .spawn_blocking(move || {
            decode(bytes, extension.as_deref()).and_then(|s| prepare(s, MAX_DURATION))
        })?
        .await
        .map_err(|e| HaexError::SpeechFailed {
            reason: format!("prepare the tone: {e}"),
        })??;
    let db = active_database(&state)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let tone = db.write(move |tx| insert(tx, &stem, &sound, now)).await?;
    Ok(tone)
}

/// Assigns an own tone to `tone` on this device, or the built-in one again (`custom_id: None`).
#[tauri::command]
pub async fn assistant_tone_assign(
    app: AppHandle,
    state: State<'_, AppState>,
    tone: ToneId,
    custom_id: Option<Uuid>,
) -> Result<()> {
    let (mut assigned, scope) = read_assigned(&app, &state).await?;
    let db = active_database(&state)?;
    match custom_id {
        Some(id) => {
            let wav = db.read(move |r| sound_of(r, id)).await?.ok_or_else(|| {
                HaexError::InvalidInput {
                    reason: "unknownTone".into(),
                }
            })?;
            if tone == ToneId::Working {
                let sound = decode_stored(&wav)?;
                if sound.duration() > MAX_WORKING_DURATION {
                    return Err(ImportProblem::TooLong.into());
                }
            }
            assigned.insert(tone, id);
        }
        None => {
            assigned.remove(&tone);
        }
    }
    save_assigned(&state, scope, &assigned).await?;
    refresh_bank(&app).await
}

/// Deletes an own tone everywhere and takes it out of this device's assignment.
#[tauri::command]
pub async fn assistant_tone_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    custom_id: Uuid,
) -> Result<()> {
    let (mut assigned, scope) = read_assigned(&app, &state).await?;
    let db = active_database(&state)?;
    db.write(move |tx| delete(tx, custom_id)).await?;
    let before = assigned.len();
    assigned.retain(|_, id| *id != custom_id);
    if assigned.len() != before {
        save_assigned(&state, scope, &assigned).await?;
    }
    refresh_bank(&app).await
}

async fn save_assigned(
    state: &State<'_, AppState>,
    scope: PrefScope,
    assigned: &HashMap<ToneId, Uuid>,
) -> Result<()> {
    let db = active_database(state)?;
    let value = format_assigned(assigned);
    db.write(move |tx| preferences::insert_or_update(tx, scope, PREF_CUSTOM, &value).map(|_| ()))
        .await?;
    Ok(())
}

/// The sound `assistant_tone_preview` plays for `custom_id`.
pub async fn stored_sound(state: &State<'_, AppState>, custom_id: Uuid) -> Result<Sound> {
    let db = active_database(state)?;
    let wav = db
        .read(move |r| sound_of(r, custom_id))
        .await?
        .ok_or_else(|| HaexError::InvalidInput {
            reason: "unknownTone".into(),
        })?;
    Ok(decode_stored(&wav)?)
}
