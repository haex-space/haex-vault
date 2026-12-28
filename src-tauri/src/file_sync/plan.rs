//! The plan of a run (research R3): what has to happen so both places match the rule, built from
//! both listings and the state of the last success without touching a place. Every decision of a
//! run is made here, so the table of the spec is the table of the tests.
//!
//! The steps come in the order they run: folders, moves, copies, then deletions and the rest, so
//! an abort never costs data before the copy is there.

use std::collections::{BTreeMap, BTreeSet};

use super::ignore::Exclusions;
use super::model::{SyncRule, SyncRuleDirection, SyncRuleSide};
use super::place::{Facts, Listing};
use super::store::{Seen, StateRow};

mod clash;
mod moves;
mod per_file;
mod two_way;

/// Hashes a run already knows, by side and path (research R5).
pub type Hashes = BTreeMap<(SyncRuleSide, String), String>;

/// Why the target of a one-way rule differs from the state (FR-010).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deviation {
    /// Changed at the target since the last success.
    Changed,
    /// Deleted at the target since the last success.
    Deleted,
    /// At the target only; unknown to the rule until now.
    Added,
}

/// One step of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Creates the folder `path` on `side`.
    Folder { side: SyncRuleSide, path: String },
    /// Moves a file on `side` from `from` to `to`, as it moved on the other side (FR-009).
    Move {
        side: SyncRuleSide,
        from: String,
        to: String,
    },
    /// Moves the version of `path` on `side` to the conflict name `to` (FR-012); the other version
    /// is copied to `path` after.
    Aside {
        side: SyncRuleSide,
        path: String,
        to: String,
    },
    /// Copies `path` from `from` to the other side; `replaces` when a file is there.
    Copy {
        from: SyncRuleSide,
        path: String,
        replaces: bool,
    },
    /// Changed on both sides of a two-way rule (FR-012): the version of `keep` keeps the name, the
    /// other moves to `aside` on its side, and both sides get both files.
    Conflict {
        path: String,
        keep: SyncRuleSide,
        aside: String,
    },
    /// The exclusion files of a two-way rule differ (FR-039): both go aside as conflict copies on
    /// both sides, and the union of their patterns becomes the exclusion file of both.
    MergeIgnore {
        aside_source: String,
        aside_target: String,
    },
    /// Equal on both sides; only the state is written (FR-012a).
    Adopt { path: String, hash: String },
    /// Deleted on the other side; mirrored into a trash (FR-019).
    Delete { side: SyncRuleSide, path: String },
    /// Deleted on the other side; waits for the user (FR-021).
    Pending { side: SyncRuleSide, path: String },
    /// Deleted on the other side; stays on purpose (FR-020).
    Keep { path: String },
    /// The target of a one-way rule differs; it is left as it is (FR-010).
    Report { path: String, what: Deviation },
    /// Gone on both sides; the state of it goes.
    Forget { path: String },
}

impl Step {
    /// Where the step runs in the order of a plan.
    fn rank(&self) -> u8 {
        match self {
            Self::Folder { .. } => 0,
            Self::Move { .. } | Self::Aside { .. } => 1,
            Self::Copy { .. } | Self::Conflict { .. } | Self::MergeIgnore { .. } => 2,
            _ => 3,
        }
    }
}

/// Everything a run would do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// Files whose hash decides a step; the run reads them and builds the plan again.
    pub hash_reads: Vec<(SyncRuleSide, String)>,
    /// Files and folders the exclusions leave out (FR-042).
    pub ignored: usize,
}

/// What a plan is built from.
pub struct Inputs<'a> {
    pub rule: &'a SyncRule,
    pub source: &'a Listing,
    pub target: &'a Listing,
    pub state: &'a [StateRow],
    pub exclusions: &'a Exclusions,
    pub hashes: &'a Hashes,
    /// The name a conflict copy of a path gets, free on both sides and not one of the names given
    /// (see [`super::conflict`]).
    pub conflict_name: &'a dyn Fn(&str, &[String]) -> String,
}

/// The plan for a rule: from the source to the target, or both ways.
pub fn build(inputs: &Inputs<'_>) -> Plan {
    if inputs.rule.is_file_rule() {
        if let Some(plan) = file_rule_plan(inputs) {
            return plan;
        }
    }
    let mut plan = Plan {
        ignored: ignored(inputs),
        ..Plan::default()
    };
    let mut planner = Planner::new(inputs, &mut plan);
    planner.forget_excluded();
    let first = planner.clashes();
    match inputs.rule.direction {
        SyncRuleDirection::Both => planner.two_way(),
        SyncRuleDirection::SourceToTarget => planner.one_way(),
    }
    plan.steps.sort_by_key(Step::rank);
    plan.steps.splice(0..0, first);
    plan.hash_reads.sort();
    plan.hash_reads.dedup();
    plan
}

/// The plan of a file rule where its table is simpler than the folder planner's (spec 074 research R4):
/// without the source file there is nothing to do, so a caller that skipped the source check still deletes
/// nothing; a copy that is missing is copied again, in either direction, whatever the state says, so a
/// deleted copy is never read as a deletion to mirror. `None` leaves the rest to the folder planner, which
/// with both files present can only adopt, copy, report or make a conflict copy.
fn file_rule_plan(inputs: &Inputs<'_>) -> Option<Plan> {
    let Some(name) = inputs.source.files.keys().next() else {
        return Some(Plan::default());
    };
    if inputs.target.files.contains_key(name) {
        return None;
    }
    Some(Plan {
        steps: vec![Step::Copy {
            from: SyncRuleSide::Source,
            path: name.clone(),
            replaces: false,
        }],
        ..Plan::default()
    })
}

fn ignored(inputs: &Inputs<'_>) -> usize {
    excluded_count(inputs.exclusions, inputs.source, inputs.target)
}

/// How many files and folders of both listings `exclusions` leave out (FR-042).
pub fn excluded_count(exclusions: &Exclusions, source: &Listing, target: &Listing) -> usize {
    [source, target]
        .iter()
        .flat_map(|listing| {
            listing
                .files
                .keys()
                .map(|path| (path, false))
                .chain(listing.folders.iter().map(|path| (path, true)))
        })
        .filter(|(path, is_dir)| exclusions.excludes(path, *is_dir))
        .count()
}

/// Whether `listing` left out `path` or a folder above it: what lies there is unknown, not gone.
fn skipped_in(listing: &Listing, path: &str) -> bool {
    listing.skipped.iter().any(|(skipped, _)| {
        path.strip_prefix(skipped.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

fn same(facts: &Facts, seen: Seen) -> bool {
    facts.size == seen.size && facts.mtime_ms == seen.mtime_ms
}

/// What became of a file on one side since the last success (FR-008: only against the state of
/// the same side).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Was {
    Same,
    Changed,
    /// There, and the state does not know it on this side.
    New,
    /// Known on this side and gone.
    Gone,
    /// Neither there nor known.
    Never,
}

/// Plans a rule: from the source to the target (FR-010) or both ways (FR-011).
struct Planner<'i, 'p> {
    inputs: &'i Inputs<'i>,
    plan: &'p mut Plan,
    state: BTreeMap<&'i str, &'i StateRow>,
    /// Paths a move already decided.
    done: BTreeSet<String>,
}

impl<'i, 'p> Planner<'i, 'p> {
    fn new(inputs: &'i Inputs<'i>, plan: &'p mut Plan) -> Self {
        let state = inputs
            .state
            .iter()
            .map(|row| (row.path.as_str(), row))
            .collect();
        Self {
            inputs,
            plan,
            state,
            done: BTreeSet::new(),
        }
    }

    fn excluded(&self, path: &str) -> bool {
        self.inputs.exclusions.excludes(path, false)
    }

    fn listing(&self, side: SyncRuleSide) -> &'i Listing {
        match side {
            SyncRuleSide::Source => self.inputs.source,
            SyncRuleSide::Target => self.inputs.target,
        }
    }

    /// The hash of `path` on `side` when known: read in this run, or given by the place.
    fn hash(&self, side: SyncRuleSide, path: &str) -> Option<&str> {
        self.inputs
            .hashes
            .get(&(side, path.to_owned()))
            .map(String::as_str)
            .or_else(|| self.listing(side).files.get(path)?.hash.as_deref())
    }

    /// The hash of `path` on `side`, or a note that the run has to read it.
    fn need_hash(&mut self, side: SyncRuleSide, path: &str) -> Option<String> {
        let hash = self.hash(side, path).map(str::to_owned);
        if hash.is_none() {
            self.plan.hash_reads.push((side, path.to_owned()));
        }
        hash
    }

    fn push(&mut self, step: Step) {
        self.plan.steps.push(step);
    }

    /// Every path of both listings and the state that is not excluded.
    fn paths(&self) -> BTreeSet<&'i str> {
        let inputs = self.inputs;
        inputs
            .source
            .files
            .keys()
            .chain(inputs.target.files.keys())
            .map(String::as_str)
            .chain(self.state.keys().copied())
            .filter(|path| {
                !self.excluded(path)
                    && !skipped_in(inputs.source, path)
                    && !skipped_in(inputs.target, path)
            })
            .collect()
    }

    fn one_way(&mut self) {
        self.folders();
        self.moves(SyncRuleSide::Source);
        for path in self.paths() {
            if !self.done.contains(path) {
                self.file(path);
            }
        }
    }

    fn two_way(&mut self) {
        self.moves(SyncRuleSide::Source);
        self.moves(SyncRuleSide::Target);
        for path in self.paths() {
            if !self.done.contains(path) {
                self.both_ways(path);
            }
        }
        self.parent_folders();
    }
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
