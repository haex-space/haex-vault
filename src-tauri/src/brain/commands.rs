//! The window's commands for the knowledge-base settings in "KI → Wissensbasis" (haex-brain T069).
//! Changing them is the guardrail action `settings.knowledge.set`, which no agent can call: which
//! sources the brain may fetch from is the user's choice (FR-028).

use std::collections::BTreeMap;

use brain_core::claim::ClaimType;
use brain_core::freshness::FreshnessPolicy;
use brain_core::settings::Settings;
use serde::{Deserialize, Serialize};
use tauri::State;
use ts_rs::TS;

use super::settings;
use super::sources::{self, SourceRefusal, SourceTopic};
use crate::error::Result;
use crate::state::AppState;
use crate::state_utils::active_database;

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;

/// `brain_core::settings::Settings` as the window sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct KnowledgeSettings {
    pub permitted_sources: Vec<String>,
    pub max_revision_attempts: u32,
    pub archive_report_max_age_days: u32,
    /// Validity in days by claim type (`measured_value`); a type without an entry follows the
    /// built-in freshness policy.
    #[ts(type = "Record<string, number>")]
    pub freshness: BTreeMap<ClaimType, u32>,
}

impl From<Settings> for KnowledgeSettings {
    fn from(settings: Settings) -> Self {
        let Settings {
            permitted_sources,
            max_revision_attempts,
            archive_report_max_age_days,
            freshness,
        } = settings;
        Self {
            permitted_sources,
            max_revision_attempts,
            archive_report_max_age_days,
            freshness,
        }
    }
}

impl From<KnowledgeSettings> for Settings {
    fn from(settings: KnowledgeSettings) -> Self {
        Self {
            permitted_sources: settings.permitted_sources,
            max_revision_attempts: settings.max_revision_attempts,
            archive_report_max_age_days: settings.archive_report_max_age_days,
            freshness: settings.freshness,
        }
    }
}

/// One claim type and its validity in the built-in freshness policy; `None` never expires.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct ClaimTypeValidity {
    pub claim_type: String,
    pub default_days: Option<u32>,
}

/// The settings as they count, every claim type with its default validity and the suggested
/// sources.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct KnowledgeSettingsView {
    pub settings: KnowledgeSettings,
    pub claim_types: Vec<ClaimTypeValidity>,
    pub catalog: Vec<SourceTopic>,
}

impl KnowledgeSettingsView {
    fn of(settings: Settings) -> Self {
        let policy = FreshnessPolicy::builtin()
            .expect("brain-core ships its freshness policy valid and tests it");
        let defaults = Settings::default();
        let claim_types = ClaimType::ALL
            .into_iter()
            .map(|ty| ClaimTypeValidity {
                claim_type: ty.as_str().to_owned(),
                default_days: policy.validity_days(ty, &defaults),
            })
            .collect();
        Self {
            settings: settings.into(),
            claim_types,
            catalog: sources::suggestions(),
        }
    }
}

/// The knowledge-base settings of the open vault.
#[tauri::command]
pub async fn brain_settings(state: State<'_, AppState>) -> Result<KnowledgeSettingsView> {
    let db = active_database(&state)?;
    Ok(KnowledgeSettingsView::of(settings::load(&db).await?))
}

#[derive(Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct BrainSettingsArgs {
    /// Settings shown when the user made the edit; only fields changed from this value apply.
    pub base: KnowledgeSettings,
    pub settings: KnowledgeSettings,
}

/// Behind `settings.knowledge.set`: kept in the open vault. Answers as [`brain_settings`] does.
#[tauri::command]
pub async fn brain_settings_set(
    state: State<'_, AppState>,
    args: BrainSettingsArgs,
) -> Result<KnowledgeSettingsView> {
    let db = active_database(&state)?;
    Ok(KnowledgeSettingsView::of(
        settings::set(&db, args.base.into(), args.settings.into()).await?,
    ))
}

/// Why `address` cannot be permitted, for the field it was typed into.
#[tauri::command]
pub fn brain_check_source(address: String) -> Option<SourceRefusal> {
    sources::refusal(&address)
}
