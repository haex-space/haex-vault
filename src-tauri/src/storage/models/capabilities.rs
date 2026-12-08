//! Writes and reads what is known about a model's capabilities: detected tool use and what the user states.

use crate::model_capabilities::{ModelCapabilities, ToolUse, UserCapabilities};
use haex_crdt::rusqlite::{params, Result};
use haex_crdt::CrdtTransaction;
/// Serializes a record for `capabilities_json`; an undetermined (or absent)
/// record becomes SQL `NULL`.
pub(super) fn capabilities_to_column(
    capabilities: Option<&ModelCapabilities>,
) -> Result<Option<String>> {
    capabilities
        .filter(|c| !c.is_undetermined())
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| haex_crdt::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

/// Writes what was found about a model's tool use into its record, keeping every other field.
/// A value of lower rank than the stored one is dropped (spec 032 FR-015: provider and catalog
/// beat the template finding, which beats a self-test). Returns whether the row changed.
///
/// A read-modify-write of `capabilities_json`, not an upsert: the rest of the record (reasoning,
/// attachments) came from another source and must survive.
pub fn set_tool_use(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
    tool_use: ToolUse,
) -> haex_crdt::Result<bool> {
    let stored: Vec<Option<String>> = tx.query_map(
        "SELECT capabilities_json FROM models WHERE id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    let Some(raw) = stored.into_iter().next() else {
        return Ok(false);
    };
    let mut capabilities = capabilities_from_column(id, raw).unwrap_or_default();
    if capabilities
        .tool_use
        .is_some_and(|current| !tool_use.may_replace(&current))
    {
        return Ok(false);
    }
    capabilities.tool_use = Some(tool_use);
    let json = capabilities_to_column(Some(&capabilities))?;
    Ok(tx.execute(
        "UPDATE models SET capabilities_json = ?1 WHERE id = ?2",
        params![json, id],
    )? > 0)
}

/// What the user stated about a model, if anything.
pub(super) fn user_stated(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
) -> haex_crdt::Result<Option<UserCapabilities>> {
    let stored: Vec<Option<String>> = tx.query_map(
        "SELECT capabilities_json FROM models WHERE id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    Ok(stored
        .into_iter()
        .next()
        .and_then(|raw| capabilities_from_column(id, raw))
        .and_then(|capabilities| capabilities.user)
        .filter(|user| !user.is_empty()))
}

/// Stores what the user states about a model and lays it over the record, keeping the rest of
/// it. An empty statement withdraws the earlier one together with the values it set. Returns the
/// new record, or `None` when the model does not exist.
pub fn set_user_capabilities(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
    user: UserCapabilities,
) -> haex_crdt::Result<Option<ModelCapabilities>> {
    let stored: Vec<Option<String>> = tx.query_map(
        "SELECT capabilities_json FROM models WHERE id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    let Some(raw) = stored.into_iter().next() else {
        return Ok(None);
    };
    let capabilities = capabilities_from_column(id, raw).unwrap_or_default();
    let capabilities = if user.is_empty() {
        capabilities.without_user()
    } else {
        let mut capabilities = capabilities.without_user();
        capabilities.user = Some(user);
        capabilities.with_user_applied()
    };
    let json = capabilities_to_column(Some(&capabilities))?;
    tx.execute(
        "UPDATE models SET capabilities_json = ?1 WHERE id = ?2",
        params![json, id],
    )?;
    Ok(Some(capabilities))
}

/// Reads `capabilities_json` leniently: a value that cannot be parsed reads
/// as "not determined" and is logged with the model id and the parse error,
/// so one corrupt row can never make the model list fail to load (spec 012
/// FR-021). The parsed record is normalized, restoring the "presets are
/// never empty" invariant that serde bypasses.
pub(crate) fn capabilities_from_column(
    model_id: &str,
    raw: Option<String>,
) -> Option<ModelCapabilities> {
    let raw = raw?;
    match serde_json::from_str::<ModelCapabilities>(&raw) {
        Ok(capabilities) => Some(capabilities.normalized()),
        Err(error) => {
            log::warn!("ignoring unreadable capabilities_json for model {model_id}: {error}");
            None
        }
    }
}
