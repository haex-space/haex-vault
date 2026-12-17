//! Deleting everything that may be deleted (spec 112 US4, T040): the single deletion of one kind, run
//! for each kind the confirmation named, in the order of the registry.

use std::future::Future;

use std::collections::BTreeSet;

use super::clear::{authorize, Clearable};
use super::registry::KINDS;
use super::report::{LocalDataLeft, LocalDataReport};
use super::{Class, KindId, Scope};
use crate::error::{HaexError, Result};

/// The kinds a "delete everything" call deletes: the ids the confirmation named, kept to the clearable
/// ones, in the order of the registry, then the confirmed `extension-cache:<id>` kinds (what the
/// extensions declare safe to delete, spec 112 R6) in the order of their ids. Shared kinds only when
/// the call includes them; protected, at-own-risk and unknown ids never. The page confirms the kinds
/// it listed, so a kind that gained data after the dialog opened is not deleted without a
/// confirmation of its own.
pub fn kinds_to_clear(confirmed: &[String], include_shared: bool) -> Vec<Clearable> {
    let mut targets: Vec<Clearable> = KINDS
        .iter()
        .filter(|def| def.class == Class::Clearable)
        .filter(|def| include_shared || def.scope == Scope::Vault)
        .filter(|def| confirmed.iter().any(|id| id == def.id))
        .filter_map(|def| authorize(def.id).ok())
        .collect();
    let caches: BTreeSet<KindId> = confirmed
        .iter()
        .map(|id| KindId::new(id.as_str()))
        .filter(KindId::is_extension_cache)
        .collect();
    targets.extend(
        caches
            .iter()
            .filter_map(|kind| authorize(kind.as_str()).ok()),
    );
    targets
}

/// A kind that could not be deleted, as a report: nothing freed, the reason in `left`. A kind in use was
/// refused before anything ran, so its byte count is exact and the vault file is as compacted as it was.
/// Any other failure may have run part of the deletion, so its size is unknown and the compaction
/// unconfirmed.
fn left_report(target: &Clearable, error: &HaexError) -> LocalDataReport {
    let refused_before_any_change = matches!(
        error,
        HaexError::LocalDataBusy { .. } | HaexError::LocalDataProtected { .. }
    );
    let why = match error {
        HaexError::LocalDataBusy { reason, .. } => reason.clone(),
        other => other.to_string(),
    };
    LocalDataReport {
        kind_id: target.kind.to_string(),
        scope: target.scope,
        freed_bytes: 0,
        measurement_error: (!refused_before_any_change)
            .then(|| format!("the deletion stopped before its size could be measured: {error}")),
        compacted: refused_before_any_change,
        needs_bytes: None,
        left: vec![LocalDataLeft {
            what: target.kind.to_string(),
            why,
        }],
    }
}

/// Runs `delete_one` for each target, one after the other, and gathers one report per target. A kind
/// that is in use or fails does not stop the rest: it is reported in `left` and the next one runs.
pub async fn clear_all<F, Fut>(targets: Vec<Clearable>, mut delete_one: F) -> Vec<LocalDataReport>
where
    F: FnMut(Clearable) -> Fut,
    Fut: Future<Output = Result<LocalDataReport>>,
{
    let mut reports = Vec::with_capacity(targets.len());
    for target in targets {
        let report = match delete_one(target.clone()).await {
            Ok(report) => report,
            Err(error) => left_report(&target, &error),
        };
        reports.push(report);
    }
    reports
}
