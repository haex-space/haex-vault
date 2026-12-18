//! Typed writes and reads for the `models` table.
//!
//! `models` is the cross-provider catalog cache. Rows are inserted when
//! a provider's model list is fetched (plan §"Anbietermodelle":
//! "Modelllisten werden immer abgefragt, nie hartkodiert") and when a
//! local GGUF is downloaded / imported.

use std::collections::HashSet;

use ::uuid::Uuid;
use haex_crdt::rusqlite::{params, Result};
use haex_crdt::CrdtTransaction;
use serde::{Deserialize, Serialize};

use crate::model_capabilities::ModelCapabilities;
use crate::storage::query::Query;
use crate::storage::uuid;

mod backfill;
mod capabilities;

pub use backfill::{backfill_local_capabilities, backfill_source_kind, backfill_tokenizer_repo};
pub(crate) use capabilities::capabilities_from_column;
use capabilities::{capabilities_to_column, user_stated};
pub use capabilities::{set_tool_use, set_user_capabilities};

/// Where a `models` row's file came from. Persisted in `source_kind`
/// (migration `0015_models_add_huggingface_source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Seeded from the built-in curated catalog.
    Catalog,
    /// Installed via the free HuggingFace discovery/download flow.
    Huggingface,
    /// Copied in from an operator-picked local file.
    Imported,
    /// An `api_key` / remote provider's model — never has a local file.
    Provider,
    /// A model the person added by its identifier (spec 121 FR-023): a provider's refresh keeps it
    /// and never lists it as its own. Stored as text, so no migration is needed.
    UserAdded,
}

impl SourceKind {
    fn as_str(self) -> &'static str {
        match self {
            SourceKind::Catalog => "catalog",
            SourceKind::Huggingface => "huggingface",
            SourceKind::Imported => "imported",
            SourceKind::Provider => "provider",
            SourceKind::UserAdded => "user_added",
        }
    }

    fn from_str(s: &str) -> Self {
        match s {
            "catalog" => SourceKind::Catalog,
            "huggingface" => SourceKind::Huggingface,
            "imported" => SourceKind::Imported,
            "user_added" => SourceKind::UserAdded,
            // Unknown/legacy values fall back to `provider`, the migration
            // default — never misclassified as `catalog`/`huggingface`.
            _ => SourceKind::Provider,
        }
    }
}

/// Visible integrity state of a local model file against its stored
/// `file_sha256` (spec 005 Entscheidung 6). Persisted in
/// `integrity_status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrityStatus {
    /// The last hash check matched `file_sha256` exactly.
    Verified,
    /// The operator explicitly accepted a mismatch via
    /// `activate_local_model_with_integrity_override`; `file_sha256` is unchanged.
    Untrusted,
    /// No check has run yet, or the row predates hashing
    /// (migration default for every pre-existing row).
    Unknown,
}

impl IntegrityStatus {
    fn as_str(self) -> &'static str {
        match self {
            IntegrityStatus::Verified => "verified",
            IntegrityStatus::Untrusted => "untrusted",
            IntegrityStatus::Unknown => "unknown",
        }
    }

    fn from_str(s: &str) -> Self {
        match s {
            "verified" => IntegrityStatus::Verified,
            "untrusted" => IntegrityStatus::Untrusted,
            _ => IntegrityStatus::Unknown,
        }
    }
}

/// Model row as stored in SQLite.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRow {
    /// Cross-provider unique id. For catalog-seeded local models this
    /// matches the catalog entry id; for API providers it is
    /// `<provider_id>:<remote_model_id>` (plan §"Datenmodell").
    pub id: String,
    pub provider_id: Uuid,
    pub name: String,
    pub context_window: Option<i64>,
    /// Epoch milliseconds. `None` for entries seeded from the built-in
    /// catalog before any live refresh.
    pub fetched_at: Option<i64>,
    /// HuggingFace repo the tokenizer.json lives in. Required for
    /// local GGUFs at `load_local_model` time. `None` for api_key /
    /// cli_delegate rows — those do not tokenize on-device.
    pub tokenizer_repo: Option<String>,
    /// HuggingFace repository id (`owner/name`) this file was installed
    /// from. `None` for catalog/imported/provider rows.
    pub hf_repo: Option<String>,
    /// The exact GGUF filename selected inside `hf_repo`. `None` unless
    /// `hf_repo` is set.
    pub hf_filename: Option<String>,
    /// Commit SHA resolved and used for the install/update that produced
    /// the current local file. `None` unless `hf_repo` is set.
    pub hf_revision: Option<String>,
    /// Optional mutable branch/tag tracked for update checks. `None` for
    /// a direct SHA pin or a non-HF row.
    pub hf_revision_ref: Option<String>,
    /// Full SHA-256 hash of the local file's content, set only after a
    /// successful atomic download/update/import publish.
    pub file_sha256: Option<String>,
    pub integrity_status: IntegrityStatus,
    pub source_kind: SourceKind,
    /// What this model supports (spec 012). Stored as JSON in
    /// `capabilities_json`; `None` means not determined — never "unsupported".
    pub capabilities: Option<ModelCapabilities>,
}

const SELECT_COLUMNS: &str = "id, provider_id, name, context_window, fetched_at, tokenizer_repo, \
     hf_repo, hf_filename, hf_revision, hf_revision_ref, file_sha256, integrity_status, source_kind, \
     capabilities_json";

/// Inserts or updates a model row while preserving CRDT column metadata on
/// conflicts.
///
/// The HF source, hash and status columns are overwritten unconditionally
/// (unlike `tokenizer_repo`'s `COALESCE`) — every caller of this function
/// passes the authoritative value for that write (a provider refresh's
/// `None`s, or a download/update/import's freshly computed source +
/// `file_sha256`). A narrower in-place status change (e.g. the integrity
/// override) uses [`set_integrity_status`] instead of a full upsert.
///
/// `capabilities_json` is overwritten unconditionally too: a refresh
/// replaces what was known about a model entirely, so a stale answer is
/// never merged with a newer one. An undetermined record is stored as SQL
/// `NULL`, not as a JSON object of nulls.
pub fn upsert_model(tx: &mut CrdtTransaction<'_>, m: &ModelRow) -> haex_crdt::Result<usize> {
    let capabilities_json = capabilities_to_column(m.capabilities.as_ref())?;
    tx.execute(
        "INSERT INTO models \
           (id, provider_id, name, context_window, fetched_at, tokenizer_repo, \
            hf_repo, hf_filename, hf_revision, hf_revision_ref, file_sha256, \
            integrity_status, source_kind, capabilities_json) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) \
         ON CONFLICT(id) DO UPDATE SET \
           provider_id = excluded.provider_id, \
           name = excluded.name, \
           context_window = excluded.context_window, \
           fetched_at = excluded.fetched_at, \
           tokenizer_repo = COALESCE(excluded.tokenizer_repo, tokenizer_repo), \
           hf_repo = excluded.hf_repo, \
           hf_filename = excluded.hf_filename, \
           hf_revision = excluded.hf_revision, \
           hf_revision_ref = excluded.hf_revision_ref, \
           file_sha256 = excluded.file_sha256, \
           integrity_status = excluded.integrity_status, \
           source_kind = excluded.source_kind, \
           capabilities_json = excluded.capabilities_json",
        params![
            m.id,
            m.provider_id.to_string(),
            m.name,
            m.context_window,
            m.fetched_at,
            m.tokenizer_repo,
            m.hf_repo,
            m.hf_filename,
            m.hf_revision,
            m.hf_revision_ref,
            m.file_sha256,
            m.integrity_status.as_str(),
            m.source_kind.as_str(),
            capabilities_json,
        ],
    )
}

/// Lists all models for a provider, ordered by name.
pub fn list_models_by_provider(
    q: &mut impl Query,
    provider_id: Uuid,
) -> haex_crdt::Result<Vec<ModelRow>> {
    q.query_map(
        &format!("SELECT {SELECT_COLUMNS} FROM models WHERE provider_id = ?1 ORDER BY name ASC"),
        params![provider_id.to_string()],
        row_to_model,
    )
}

/// Renames a model the person added; a listed model keeps the name its provider gave it. Returns
/// whether a row changed.
pub fn rename_user_added(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
    name: &str,
) -> haex_crdt::Result<usize> {
    tx.execute(
        "UPDATE models SET name = ?1 WHERE id = ?2 AND source_kind = 'user_added'",
        params![name, id],
    )
}

/// Deletes a model the person added; a listed model is never deleted here. Returns whether a row
/// went.
pub fn delete_user_added(tx: &mut CrdtTransaction<'_>, id: &str) -> haex_crdt::Result<usize> {
    tx.execute(
        "DELETE FROM models WHERE id = ?1 AND source_kind = 'user_added'",
        params![id],
    )
}

/// Lists all models across every provider.
pub fn list_all_models(q: &mut impl Query) -> haex_crdt::Result<Vec<ModelRow>> {
    q.query_map(
        &format!("SELECT {SELECT_COLUMNS} FROM models ORDER BY name ASC"),
        &[],
        row_to_model,
    )
}

/// Reads a single model row by id, or `None` when missing.
pub fn get_model(q: &mut impl Query, id: &str) -> haex_crdt::Result<Option<ModelRow>> {
    q.query_row(
        &format!("SELECT {SELECT_COLUMNS} FROM models WHERE id = ?1"),
        params![id],
        row_to_model,
    )
}

/// Narrowly updates `integrity_status` without touching any other column —
/// in particular never `file_sha256` (research.md Entscheidung 6: "Das
/// Setzen einer neuen erwarteten SHA ist nur Bestandteil eines
/// erfolgreichen Downloads, Updates oder Imports; ein Load darf sie
/// niemals aktualisieren"). Used both by a successful pre-load hash match
/// (-> `Verified`) and by the explicit `activate_local_model_with_integrity_override`
/// path (-> `Untrusted`).
pub fn set_integrity_status(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
    status: IntegrityStatus,
) -> haex_crdt::Result<usize> {
    tx.execute(
        "UPDATE models SET integrity_status = ?1 WHERE id = ?2",
        params![status.as_str(), id],
    )
}

/// Records a successful upstream revision replacement for the same model
/// id: new commit SHA, new file hash, status reset to `verified`. Does not
/// touch `hf_revision_ref` — the tracked branch/tag is unchanged by an
/// update. Only called after the new file has been atomically published
/// (data-model.md "Ein Update ersetzt die Datei unter derselben Modell-ID
/// erst nach erfolgreicher atomarer Veröffentlichung").
pub fn update_hf_revision_and_hash(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
    new_revision: &str,
    new_file_sha256: &str,
) -> haex_crdt::Result<usize> {
    tx.execute(
        "UPDATE models SET hf_revision = ?1, file_sha256 = ?2, integrity_status = ?3 WHERE id = ?4",
        params![
            new_revision,
            new_file_sha256,
            IntegrityStatus::Verified.as_str(),
            id
        ],
    )
}

/// Replaces the entire model cache for a provider: every entry in
/// `fresh` is upserted, then rows for `provider_id` that are absent
/// from `fresh` are removed. Run it in one `write` so a partial refresh
/// cannot leave the cache in an inconsistent state.
///
/// Order matters, and so does upserting rather than delete-then-insert.
/// `models` is CRDT-tracked: a DELETE fires the BEFORE-DELETE trigger,
/// which appends a tombstone to `haex_deleted_rows` carrying
/// the transaction HLC. That value is pinned per transaction, so a
/// re-INSERT of the same id in the same transaction lands on the *same*
/// HLC — and `delete_shadows_insert` resolves that tie in favour of the
/// delete, meaning a peer applying the payload would drop every
/// refreshed row. Touching only the rows that actually changed keeps
/// the delete-log free of tombstones for surviving models.
///
/// Upserting also tolerates a provider that reports the same model id
/// twice (cursor pagination can overlap when the remote catalog changes
/// mid-listing) — a plain INSERT would abort the whole refresh on the
/// primary-key conflict.
///
/// A failed remote fetch never reaches this function — callers only
/// invoke it on success, keeping the previous cache intact on error
/// per plan §"Anbietermodelle" ("Fehlgeschlagener Abruf erhält den
/// vorhandenen Cache").
pub fn replace_provider_models(
    tx: &mut CrdtTransaction<'_>,
    provider_id: Uuid,
    fresh: &[ModelRow],
) -> haex_crdt::Result<()> {
    for m in fresh {
        // One thing survives a refresh: what the user stated about the model (spec 055 FR-019).
        // The provider's answer is merged under it; nothing else of the old record is kept.
        match user_stated(tx, &m.id)? {
            Some(user) => {
                let mut row = m.clone();
                let mut capabilities = row.capabilities.take().unwrap_or_default();
                capabilities.user = Some(user);
                row.capabilities = Some(capabilities.with_user_applied());
                upsert_model(tx, &row)?;
            }
            None => {
                upsert_model(tx, m)?;
            }
        }
    }

    let keep: HashSet<&str> = fresh.iter().map(|m| m.id.as_str()).collect();
    // A model the person added stays through every refresh (spec 121 FR-022).
    let stale: Vec<String> = tx
        .query_map(
            "SELECT id FROM models WHERE provider_id = ?1 AND source_kind <> 'user_added'",
            params![provider_id.to_string()],
            |r| r.get::<_, String>(0),
        )?
        .into_iter()
        .filter(|id| !keep.contains(id.as_str()))
        .collect();
    for id in stale {
        tx.execute("DELETE FROM models WHERE id = ?1", params![id])?;
    }
    Ok(())
}

/// Deletes every model of a provider that is going away, the ones the person added included
/// (spec 121 FR-019). [`replace_provider_models`] keeps those through a refresh; here no provider
/// is left to own them. Only the rows that exist are touched, for the delete-log's sake.
pub fn delete_provider_models(
    tx: &mut CrdtTransaction<'_>,
    provider_id: Uuid,
) -> haex_crdt::Result<()> {
    let ids: Vec<String> = tx.query_map(
        "SELECT id FROM models WHERE provider_id = ?1",
        params![provider_id.to_string()],
        |r| r.get::<_, String>(0),
    )?;
    for id in ids {
        tx.execute("DELETE FROM models WHERE id = ?1", params![id])?;
    }
    Ok(())
}

fn row_to_model(row: &haex_crdt::rusqlite::Row<'_>) -> Result<ModelRow> {
    let integrity_status_str: String = row.get(11)?;
    let source_kind_str: String = row.get(12)?;
    let id: String = row.get(0)?;
    let capabilities = capabilities_from_column(&id, row.get(13)?);
    Ok(ModelRow {
        id,
        provider_id: uuid::from_row(row, 1)?,
        name: row.get(2)?,
        context_window: row.get(3)?,
        fetched_at: row.get(4)?,
        tokenizer_repo: row.get(5)?,
        hf_repo: row.get(6)?,
        hf_filename: row.get(7)?,
        hf_revision: row.get(8)?,
        hf_revision_ref: row.get(9)?,
        file_sha256: row.get(10)?,
        integrity_status: IntegrityStatus::from_str(&integrity_status_str),
        source_kind: SourceKind::from_str(&source_kind_str),
        capabilities,
    })
}

#[cfg(test)]
#[path = "models_tests.rs"]
mod models_tests;
