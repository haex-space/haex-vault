//! Commands of "Merge duplicates" (spec 119). They run on every device: the address book of a
//! desktop has duplicates too. A merge waits for a run of the sync with a phone that is under way,
//! and holds the next one until it is done (FR-010).

use std::sync::Arc;

use serde::Deserialize;
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;

use super::service;
use crate::contacts::access::Caller;
use crate::contacts::duplicates::pass::Overview;
use crate::contacts::phone::trigger::PhoneRuns;
use crate::error::{HaexError, Result};
use crate::state::AppState;

/// Two contacts of the overview.
#[derive(Debug, Deserialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "ContactsDuplicatePairArg"
)]
#[serde(rename_all = "camelCase")]
pub struct PairArg {
    pub first: String,
    pub second: String,
}

/// A clear group as the person saw it, used to reject a stale choice after edits or sync.
#[derive(Debug, Deserialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "ContactsDuplicateGroupArg"
)]
#[serde(rename_all = "camelCase")]
pub struct GroupArg {
    pub winner: String,
    pub losers: Vec<String>,
}

#[derive(Debug, Deserialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "ContactsDuplicatesMergeArgs"
)]
#[serde(rename_all = "camelCase")]
pub struct MergeArgs {
    /// The clear groups to merge, with the exact participants the person reviewed.
    pub groups: Vec<GroupArg>,
    /// The uncertain pairs to merge.
    pub pairs: Vec<PairArg>,
    /// Decisions that two contacts are different people.
    pub keep_apart: Vec<PairArg>,
}

/// The groups that merge and the pairs to ask about.
#[tauri::command]
pub async fn contacts_duplicates_list(state: State<'_, AppState>) -> Result<Overview> {
    service(&state)?.duplicates_overview(&Caller::User).await
}

/// Merges what the person chose; returns how many contacts merged away.
#[tauri::command]
pub async fn contacts_duplicates_merge(
    app: AppHandle,
    state: State<'_, AppState>,
    args: MergeArgs,
) -> Result<usize> {
    let service = service(&state)?;
    let runs = app
        .try_state::<Arc<PhoneRuns>>()
        .map(|runs| Arc::clone(&runs));
    state
        .gate()
        .spawn_blocking(move || {
            let _held = runs.as_ref().map(|runs| runs.hold());
            let pairs = args
                .pairs
                .into_iter()
                .map(|p| (p.first, p.second))
                .collect();
            let keep_apart = args
                .keep_apart
                .into_iter()
                .map(|p| (p.first, p.second))
                .collect();
            let groups = args
                .groups
                .into_iter()
                .map(|group| (group.winner, group.losers))
                .collect();
            tauri::async_runtime::block_on(service.duplicates_merge(
                &Caller::User,
                groups,
                pairs,
                keep_apart,
            ))
        })?
        .await
        .map_err(|error| HaexError::ContactsInvalid {
            reason: error.to_string(),
        })?
}

/// Two contacts are two people.
#[tauri::command]
pub async fn contacts_duplicates_keep_apart(
    state: State<'_, AppState>,
    args: PairArg,
) -> Result<()> {
    service(&state)?
        .duplicates_keep_apart(&Caller::User, (args.first, args.second))
        .await
}
