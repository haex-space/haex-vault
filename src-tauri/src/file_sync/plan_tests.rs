//! The plan of a one-way rule A → B (spec 061 Story 1, FR-009, FR-010, FR-012a, FR-013, FR-019 to
//! FR-021) and of a two-way rule (Story 2, FR-011 to FR-013, FR-039): one test per row of the
//! table, plus moves, first meetings and the order of the steps.

use super::*;
use crate::file_sync::model::{SyncRuleDeleteMode, SyncRuleDirection, SyncRulePlace};
use crate::file_sync::place::SkipReason;
use crate::files::SourceRef;

#[path = "plan_file_rules_tests.rs"]
mod file_rules;
#[path = "plan_one_way_tests.rs"]
mod one_way;
#[path = "plan_two_way_tests.rs"]
mod two_way;

fn rule(delete_mode: SyncRuleDeleteMode) -> SyncRule {
    let place = |path: &str| SyncRulePlace {
        location: SourceRef::Device,
        path: path.to_owned(),
    };
    SyncRule {
        id: "r".to_owned(),
        name: "r".to_owned(),
        source: place("/a"),
        target: place("/b"),
        source_kind: crate::file_sync::model::SyncRuleSourceKind::Folder,
        direction: SyncRuleDirection::SourceToTarget,
        delete_mode,
        interval_secs: 900,
        enabled: true,
        allow_decrypted: false,
        created_at: String::new(),
        updated_at: String::new(),
        last_run_at: None,
        last_outcome: None,
        last_error: None,
    }
}

fn facts(size: u64, mtime_ms: i64) -> Facts {
    Facts {
        size,
        mtime_ms,
        hash: None,
    }
}

fn listing(files: &[(&str, u64, i64)]) -> Listing {
    let mut listing = Listing::default();
    for (path, size, mtime) in files {
        listing
            .files
            .insert((*path).to_owned(), facts(*size, *mtime));
    }
    listing
}

/// `listing` with `path` left out because it could not be read (FR-018).
fn unreadable(files: &[(&str, u64, i64)], path: &str) -> Listing {
    let mut listing = listing(files);
    listing
        .skipped
        .push((path.to_owned(), SkipReason::NoAccess));
    listing
}

fn seen(size: u64, mtime_ms: i64) -> Option<Seen> {
    Some(Seen { size, mtime_ms })
}

fn row(path: &str, source: Option<Seen>, target: Option<Seen>) -> StateRow {
    StateRow {
        path: path.to_owned(),
        source,
        target,
        kept: false,
        hash: None,
    }
}

struct Case {
    rule: SyncRule,
    source: Listing,
    target: Listing,
    state: Vec<StateRow>,
    hashes: Hashes,
    ignore: Option<&'static str>,
}

impl Case {
    fn new(source: Listing, target: Listing, state: Vec<StateRow>) -> Self {
        Self {
            rule: rule(SyncRuleDeleteMode::Keep),
            source,
            target,
            state,
            hashes: Hashes::new(),
            ignore: None,
        }
    }

    fn mode(mut self, mode: SyncRuleDeleteMode) -> Self {
        self.rule.delete_mode = mode;
        self
    }

    /// The rule is a file rule: its source is the one file, and it keeps and never deletes.
    fn file_rule(mut self) -> Self {
        self.rule.source_kind = crate::file_sync::model::SyncRuleSourceKind::File;
        self.rule.delete_mode = SyncRuleDeleteMode::Keep;
        self
    }

    fn both(mut self) -> Self {
        self.rule.direction = SyncRuleDirection::Both;
        self.rule.delete_mode = SyncRuleDeleteMode::Mirror;
        self
    }

    fn hash(mut self, side: SyncRuleSide, path: &str, hash: &str) -> Self {
        self.hashes.insert((side, path.to_owned()), hash.to_owned());
        self
    }

    fn plan(&self) -> Plan {
        let exclusions = Exclusions::new(self.ignore, None).unwrap();
        build(&Inputs {
            rule: &self.rule,
            source: &self.source,
            target: &self.target,
            state: &self.state,
            exclusions: &exclusions,
            hashes: &self.hashes,
            conflict_name: &|path, taken| match taken.len() {
                0 => format!("{path}.conflict"),
                n => format!("{path}.conflict{}", n + 1),
            },
        })
    }
}

fn copy(path: &str, replaces: bool) -> Step {
    copy_from(SyncRuleSide::Source, path, replaces)
}

fn copy_from(from: SyncRuleSide, path: &str, replaces: bool) -> Step {
    Step::Copy {
        from,
        path: path.to_owned(),
        replaces,
    }
}

fn report(path: &str, what: Deviation) -> Step {
    Step::Report {
        path: path.to_owned(),
        what,
    }
}

// ---- file rules (spec 074) ----

fn steps_touching_files(plan: &Plan) -> Vec<&Step> {
    plan.steps
        .iter()
        .filter(|step| {
            matches!(
                step,
                Step::Delete { .. }
                    | Step::Pending { .. }
                    | Step::Keep { .. }
                    | Step::Forget { .. }
            )
        })
        .collect()
}
