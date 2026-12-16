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

#[derive(Debug, Deserialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "ContactsDuplicatesMergeArgs"
)]
#[serde(rename_all = "camelCase")]
pub struct MergeArgs {
    /// The groups to merge, by the id of the contact that stays.
    pub winners: Vec<String>,
    /// The uncertain pairs to merge.
    pub pairs: Vec<PairArg>,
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
            tauri::async_runtime::block_on(service.duplicates_merge(
                &Caller::User,
                args.winners,
                pairs,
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
