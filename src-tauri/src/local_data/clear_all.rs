//! Deleting everything that may be deleted (spec 112 US4, T040): the single deletion of one kind, run
//! for each clearable kind that has data, in the order of the registry.

use std::future::Future;

use super::clear::{authorize, Clearable};
use super::overview::LocalDataOverview;
use super::registry::KINDS;
use super::report::{LocalDataLeft, LocalDataReport};
use super::{Class, Scope};
use crate::error::{HaexError, Result};

/// The kinds a "delete everything" call deletes: clearable, with data (`can_clear`), in the order of the
/// registry. Shared kinds only when the call includes them; protected kinds never.
pub fn kinds_to_clear(overview: &LocalDataOverview, include_shared: bool) -> Vec<Clearable> {
    KINDS
        .iter()
        .filter(|def| def.class == Class::Clearable)
        .filter(|def| include_shared || def.scope == Scope::Vault)
        .filter(|def| {
            overview
                .kinds
                .iter()
                .any(|kind| kind.id == def.id && kind.can_clear)
        })
        .filter_map(|def| authorize(def.id).ok())
        .collect()
}

/// A kind that could not be deleted, as a report: nothing freed, the reason in `left`.
fn left_report(target: &Clearable, error: &HaexError) -> LocalDataReport {
    let why = match error {
        HaexError::LocalDataBusy { reason, .. } => reason.clone(),
        other => other.to_string(),
    };
    LocalDataReport {
        kind_id: target.kind.to_string(),
        scope: target.scope,
        freed_bytes: 0,
        measurement_error: None,
        compacted: true,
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
