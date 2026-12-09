//! What a plan implies for its steps: the folders they need, the totals they move and the path and side each step works on.

use super::super::ignore::IGNORE_FILE;
use super::super::model::SyncRuleSide;
use super::super::place::{split, Facts};
use super::super::plan::Step;
use super::super::store::Seen;
use super::Target;
use std::collections::BTreeSet;

/// The folders a file of the plan goes into, on a place where that makes the folder: their steps
/// need no request (a folder of an object storage is the prefix of its objects).
pub(super) fn implied_folders(
    target: &Target<'_>,
    steps: &[Step],
) -> BTreeSet<(SyncRuleSide, String)> {
    let mut implied = BTreeSet::new();
    let mut add = |side: SyncRuleSide, path: &str| {
        if !target.place(side).implies_folders() {
            return;
        }
        let mut folder = split(path).0;
        while !folder.is_empty() {
            implied.insert((side, folder.to_owned()));
            folder = split(folder).0;
        }
    };
    for step in steps {
        match step {
            Step::Copy { from, path, .. } => add(from.other(), path),
            Step::Move { side, to, .. } => add(*side, to),
            _ => {}
        }
    }
    implied
}

/// How many files the copy steps move, and how many bytes they hold.
pub(super) fn copy_totals(target: &Target<'_>, steps: &[Step]) -> (u32, u64) {
    steps
        .iter()
        .fold((0, 0), |(files, bytes), step| match step {
            Step::Copy { from, path, .. } => {
                let size = target
                    .listing(*from)
                    .files
                    .get(path.as_str())
                    .map_or(0, |facts| facts.size);
                (files + 1, bytes + size)
            }
            _ => (files, bytes),
        })
}

pub(super) fn path_of(step: &Step) -> &str {
    match step {
        Step::Folder { path, .. }
        | Step::Aside { path, .. }
        | Step::Copy { path, .. }
        | Step::Conflict { path, .. }
        | Step::Adopt { path, .. }
        | Step::Delete { path, .. }
        | Step::Pending { path, .. }
        | Step::Keep { path }
        | Step::Report { path, .. }
        | Step::Forget { path } => path,
        Step::Move { from, .. } => from,
        Step::MergeIgnore { .. } => IGNORE_FILE,
    }
}

/// The side a step works on.
pub(super) fn side_of(step: &Step) -> SyncRuleSide {
    match step {
        Step::Folder { side, .. }
        | Step::Move { side, .. }
        | Step::Aside { side, .. }
        | Step::Delete { side, .. }
        | Step::Pending { side, .. } => *side,
        Step::Copy { from, .. } => from.other(),
        Step::Conflict { keep, .. } => keep.other(),
        Step::Adopt { .. }
        | Step::Keep { .. }
        | Step::Report { .. }
        | Step::Forget { .. }
        | Step::MergeIgnore { .. } => SyncRuleSide::Target,
    }
}

pub(super) fn seen(facts: &Facts) -> Seen {
    Seen {
        size: facts.size,
        mtime_ms: facts.mtime_ms,
    }
}
