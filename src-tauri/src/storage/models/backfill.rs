//! Fills columns of existing rows that later migrations added: tokenizer repository, source kind and local capabilities.

use super::capabilities_to_column;
use crate::model_capabilities::ModelCapabilities;
use ::uuid::Uuid;
use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;

/// Fills `tokenizer_repo` for the ids in `catalog` that still have the
/// column NULL. Idempotent — the `WHERE tokenizer_repo IS NULL` clause
/// filters out any row already populated, and a second pass updates
/// nothing.
///
/// Driven by the catalog rather than by a scan of the table: rows
/// written by `replace_provider_models` keep `tokenizer_repo` NULL
/// forever (API providers tokenize server-side), so scanning for NULLs
/// would re-read every remote model on every call. Bounded by the
/// catalog size, which is what makes this safe during open-time maintenance.
pub fn backfill_tokenizer_repo(
    tx: &mut CrdtTransaction<'_>,
    catalog: &[(&str, &str)],
) -> haex_crdt::Result<usize> {
    let mut updated = 0usize;
    for (id, repo) in catalog {
        updated += tx.execute(
            "UPDATE models SET tokenizer_repo = ?1 WHERE id = ?2 AND tokenizer_repo IS NULL",
            params![repo, id],
        )?;
    }
    Ok(updated)
}

/// Reclassifies pre-`0015` local-provider rows from the migration default
/// `source_kind = 'provider'` into `catalog` or `imported`. A SQL-only
/// migration cannot see the compiled catalog id list, so this mirrors the
/// existing [`backfill_tokenizer_repo`] idiom: driven by the (small,
/// compile-time) catalog rather than a full-table scan, called from
/// open-time maintenance. Idempotent — every
/// `WHERE` clause re-selects only rows still at the migration default.
///
/// Rows under an `api_key` provider are never touched: the `provider_id =
/// ?1` (local provider) predicate excludes them, so a true provider row
/// keeps `source_kind = 'provider'` regardless of its id.
pub fn backfill_source_kind(
    tx: &mut CrdtTransaction<'_>,
    local_provider_id: Uuid,
    catalog_ids: &[&str],
) -> haex_crdt::Result<usize> {
    let local_provider = local_provider_id.to_string();
    let mut updated = 0usize;
    for id in catalog_ids {
        updated += tx.execute(
            "UPDATE models SET source_kind = 'catalog' \
             WHERE id = ?1 AND provider_id = ?2 AND source_kind = 'provider'",
            params![id, local_provider],
        )?;
    }
    // `NOT IN ()` is invalid SQLite syntax for an empty list — fall back
    // to the unconditional form when there is nothing to exclude.
    let sql = if catalog_ids.is_empty() {
        "UPDATE models SET source_kind = 'imported' \
         WHERE provider_id = ?1 AND source_kind = 'provider'"
            .to_string()
    } else {
        let placeholders = std::iter::repeat_n("?", catalog_ids.len())
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "UPDATE models SET source_kind = 'imported' \
             WHERE provider_id = ?1 AND source_kind = 'provider' AND id NOT IN ({placeholders})"
        )
    };
    let mut params_vec: Vec<&dyn haex_crdt::rusqlite::ToSql> = vec![&local_provider];
    for id in catalog_ids {
        params_vec.push(id);
    }
    updated += tx.execute(&sql, params_vec.as_slice())?;
    Ok(updated)
}

/// Fills `capabilities_json` for local-provider rows that still have it
/// `NULL` — models registered before migration `0018`, which have no
/// provider refresh to fill them. A sibling of [`backfill_source_kind`]:
/// idempotent (only rows still at `NULL` are selected) and driven by the
/// local provider's own rows, so `api_key`/`cli_delegate` rows — whose
/// `NULL` honestly means "not refreshed yet" — are never touched.
///
/// Runs during open-time maintenance, so the installed-model listing remains
/// a read-only hot path.
pub fn backfill_local_capabilities(
    tx: &mut CrdtTransaction<'_>,
    local_provider_id: Uuid,
) -> haex_crdt::Result<usize> {
    let pending: Vec<String> = tx.query_map(
        "SELECT id FROM models WHERE provider_id = ?1 AND capabilities_json IS NULL",
        params![local_provider_id.to_string()],
        |r| r.get(0),
    )?;
    let mut updated = 0usize;
    for id in pending {
        let json = capabilities_to_column(Some(&ModelCapabilities::local(&id)))?;
        updated += tx.execute(
            "UPDATE models SET capabilities_json = ?1 WHERE id = ?2 AND capabilities_json IS NULL",
            params![json, id],
        )?;
    }
    Ok(updated)
}
