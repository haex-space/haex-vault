//! What a run reads off its listings: what was there, a place that lists empty, and the words of
//! the log.

use std::collections::{BTreeMap, BTreeSet};

use super::super::model::{SyncRule, SyncRuleSide};
use super::super::place::SkipReason;
use super::super::scan::Scanned;
use super::super::store::StateRow;

/// Every file and folder of both listings.
pub(super) fn listed(scanned: &Scanned) -> BTreeSet<String> {
    [&scanned.source, &scanned.target]
        .iter()
        .flat_map(|listing| listing.files.keys().chain(&listing.folders))
        .cloned()
        .collect()
}

/// The side that lists no files although the state knows files there (FR-022). An empty target
/// on a first run is fine.
pub(super) fn emptied(
    rule: &SyncRule,
    scanned: &Scanned,
    state: &[StateRow],
) -> Option<SyncRuleSide> {
    let mut known: BTreeMap<SyncRuleSide, bool> = BTreeMap::new();
    for row in state {
        if row.source.is_some() {
            known.insert(SyncRuleSide::Source, true);
        }
        if row.target.is_some() {
            known.insert(SyncRuleSide::Target, true);
        }
    }
    [
        (SyncRuleSide::Source, &scanned.source),
        (SyncRuleSide::Target, &scanned.target),
    ]
    .into_iter()
    .find(|(side, listing)| {
        // The copy of a file rule is copied again when it is gone: it is no emptied place.
        let copy_of_a_file_rule = rule.is_file_rule() && *side == SyncRuleSide::Target;
        !copy_of_a_file_rule && known.contains_key(side) && listing.files.is_empty()
    })
    .map(|(side, _)| side)
}

/// The detail of a skipped file in the log; the window translates it.
pub(super) fn skip_reason(reason: SkipReason) -> &'static str {
    match reason {
        SkipReason::Link => "link",
        SkipReason::NoAccess => "noAccess",
        SkipReason::BadName => "badName",
    }
}

pub(super) fn name(side: SyncRuleSide) -> &'static str {
    match side {
        SyncRuleSide::Source => "source",
        SyncRuleSide::Target => "target",
    }
}
