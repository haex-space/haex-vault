//! What goes with a provider when it is removed or signed out (spec 121 FR-019): its models and
//! every place that names one of them, so no list, grant or profile keeps a model that cannot run.
//! All of it is one transaction with the removal of the provider row, through the CRDT-tracked
//! tables, so the removal is a synced delete on every device. Chat history keeps what it recorded:
//! a thread that used a model still names it.

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use crate::storage::hidden_models;
use crate::storage::models as models_store;
use crate::storage::preferences::{self, PrefScope};

/// The vault preference that holds the picker's favorites, a JSON list of model ids (spec 120).
const PREF_MODEL_FAVORITES: &str = "chat.model.favorites";

/// A provider is removed: its models go, the ones the person added too, and so does what was
/// hidden under it, together with every reference to them (see [`remove_references`]).
pub(crate) fn remove_provider(tx: &mut CrdtTransaction<'_>, id: Uuid) -> haex_crdt::Result<()> {
    models_store::delete_provider_models(tx, id)?;
    hidden_models::forget_provider(tx, id)?;
    remove_references(tx, id)
}

/// A subscription provider is signed out: the models it listed go with every reference to them,
/// while the models the person added and the hidden list stay (spec 121 FR-022: they survive a
/// re-sign-in).
pub(crate) fn sign_out(tx: &mut CrdtTransaction<'_>, id: Uuid) -> haex_crdt::Result<()> {
    models_store::replace_provider_models(tx, id, &[])?;
    remove_references(tx, id)
}

/// Removes every reference to the models of provider `id`: the extensions' remembered grants and
/// denials (installed and development versions), their default model, the profile membership of
/// the provider and of its models, and their place among the favorites.
fn remove_references(tx: &mut CrdtTransaction<'_>, id: Uuid) -> haex_crdt::Result<()> {
    let model_prefix = format!("{id}:");
    let prefix_len = model_prefix.chars().count() as i64;
    for table in ["extension_permissions", "dev_extension_permissions_no_sync"] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE kind = 'model' AND substr(target, 1, ?1) = ?2"),
            params![prefix_len, model_prefix],
        )?;
    }
    tx.execute(
        "DELETE FROM extension_default_model WHERE substr(model_id, 1, ?1) = ?2",
        params![prefix_len, model_prefix],
    )?;
    // A provider is a member by its own row; a model's row is a legacy one that named the model.
    let legacy_prefix = format!("model:{model_prefix}");
    tx.execute(
        "DELETE FROM haex_agent_profile_members \
         WHERE subject = ?1 OR substr(subject, 1, ?2) = ?3",
        params![
            format!("provider:{id}"),
            legacy_prefix.chars().count() as i64,
            legacy_prefix
        ],
    )?;
    remove_from_favorites(tx, &model_prefix)
}

/// Takes the models with `model_prefix` out of the stored favorites; an unreadable value stays.
fn remove_from_favorites(
    tx: &mut CrdtTransaction<'_>,
    model_prefix: &str,
) -> haex_crdt::Result<()> {
    let scope = PrefScope::Vault;
    let Some(stored) = preferences::get(tx, scope, PREF_MODEL_FAVORITES)? else {
        return Ok(());
    };
    let Ok(list) = serde_json::from_str::<Vec<String>>(&stored) else {
        return Ok(());
    };
    let kept: Vec<&String> = list
        .iter()
        .filter(|model| !model.starts_with(model_prefix))
        .collect();
    if kept.len() == list.len() {
        return Ok(());
    }
    let value = serde_json::to_string(&kept).unwrap_or_else(|_| "[]".to_owned());
    preferences::insert_or_update(tx, scope, PREF_MODEL_FAVORITES, &value)?;
    Ok(())
}
