//! Which subscription vendors are held back because their approvals are not verified (spec 096
//! plan D6, FR-010; spec 122 FR-010). The model picker and the settings page ask and say why.

use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::adapters::cli_delegate::autonomy::AutonomyMode;
use crate::adapters::cli_delegate::{abacus_approvals_verified, DelegateVendor};
use crate::agent_profiles::resolve::rights_of;
use crate::agent_profiles::Subject;
use crate::cli_tools::runtime::DelegateTools;
use crate::error::Result;
use crate::storage::providers::{self, ProviderKind};
use crate::storage::query::Query;
use crate::AppState;

/// The vendors whose version in use, or whose way of asking, is not verified, and whose agent
/// profile asks before actions. A profile that runs the vendor ungated is offered its models.
#[tauri::command]
pub async fn cli_delegate_unverified_approvals(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<String>> {
    let tools = crate::cli_tools::tools_of_open_vault(&app, &state)?;
    let unverified = held_back(&tools);
    if unverified.is_empty() {
        return Ok(Vec::new());
    }
    let db = super::active_database(&state)?;
    db.read(move |q| asking_among(q, &unverified)).await
}

/// The vendors whose version in use, or whose way of asking, is not verified.
pub(super) fn held_back(tools: &DelegateTools) -> Vec<&'static str> {
    // A vendor without an installation is judged by what an install would bring: a tested one.
    let verified =
        |vendor: DelegateVendor| tools.approvals_verified(vendor.as_str()).unwrap_or(true);
    let mut unverified = Vec::new();
    for vendor in [DelegateVendor::Claude, DelegateVendor::Codex] {
        if !verified(vendor) {
            unverified.push(vendor.as_str());
        }
    }
    if !(abacus_approvals_verified() && verified(DelegateVendor::Abacus)) {
        unverified.push(DelegateVendor::Abacus.as_str());
    }
    unverified
}

/// Those of `vendors` whose provider is in a profile that asks. A vendor without a provider goes
/// by "Standard", which a new provider starts in.
pub(super) fn asking_among(q: &mut impl Query, vendors: &[&str]) -> haex_crdt::Result<Vec<String>> {
    let providers = providers::list_providers(q)?;
    let mut asking = Vec::new();
    for vendor in vendors {
        let mut subjects: Vec<Uuid> = providers
            .iter()
            .filter(|p| {
                p.kind == ProviderKind::CliDelegate && p.adapter.as_deref() == Some(*vendor)
            })
            .map(|p| p.id)
            .collect();
        if subjects.is_empty() {
            subjects.push(Uuid::nil());
        }
        for id in subjects {
            let delegate = rights_of(q, &Subject::Provider(id))?.delegate;
            if delegate.is_none_or(|delegate| delegate.autonomy != AutonomyMode::Ungated) {
                asking.push((*vendor).to_owned());
                break;
            }
        }
    }
    Ok(asking)
}
