//! Planning one file present on at least one side: first meetings, conflicts, deletions and copies.

use super::super::model::{SyncRuleDeleteMode, SyncRuleDirection, SyncRuleSide};
use super::super::store::StateRow;
use super::{same, Deviation, Planner, Step, Was};

impl<'i, 'p> Planner<'i, 'p> {
    pub(super) fn file(&mut self, path: &str) {
        let inputs = self.inputs;
        let source = inputs.source.files.get(path);
        let target = inputs.target.files.get(path);
        let row = self.state.get(path).copied();
        let known_source = row.and_then(|row| row.source);
        let known_target = row.and_then(|row| row.target);
        let target_same = match (target, known_target) {
            (Some(facts), Some(seen)) => same(facts, seen),
            _ => false,
        };
        match (source, known_source) {
            // New at the source, or only known at the target so far.
            (Some(_), None) => match target {
                None => self.push(Step::Copy {
                    from: SyncRuleSide::Source,
                    path: path.to_owned(),
                    replaces: false,
                }),
                Some(_) => self.first_meeting(path),
            },
            (Some(facts), Some(seen)) => {
                if same(facts, seen) {
                    match target {
                        None if known_target.is_some() => self.push(Step::Report {
                            path: path.to_owned(),
                            what: Deviation::Deleted,
                        }),
                        None => self.push(Step::Copy {
                            from: SyncRuleSide::Source,
                            path: path.to_owned(),
                            replaces: false,
                        }),
                        Some(_) if !target_same => self.push(Step::Report {
                            path: path.to_owned(),
                            what: Deviation::Changed,
                        }),
                        Some(_) => {}
                    }
                } else {
                    match target {
                        None => self.push(Step::Copy {
                            from: SyncRuleSide::Source,
                            path: path.to_owned(),
                            replaces: false,
                        }),
                        Some(_) if target_same => self.push(Step::Copy {
                            from: SyncRuleSide::Source,
                            path: path.to_owned(),
                            replaces: true,
                        }),
                        // Changed on both: the target's version goes aside, nothing is lost.
                        Some(_) => self.aside_and_copy(path),
                    }
                }
            }
            // Deleted at A since the last success.
            (None, Some(_)) => match target {
                None => self.push(Step::Forget {
                    path: path.to_owned(),
                }),
                Some(_) if row.is_some_and(|row| row.kept) => {}
                Some(_) if target_same => self.deleted_at_source(path),
                // The target changed meanwhile; it stays (FR-013).
                Some(_) => self.push(Step::Report {
                    path: path.to_owned(),
                    what: Deviation::Changed,
                }),
            },
            (None, None) => match target {
                Some(_) if !target_same => self.push(Step::Report {
                    path: path.to_owned(),
                    what: Deviation::Added,
                }),
                Some(_) => {}
                None => self.push(Step::Forget {
                    path: path.to_owned(),
                }),
            },
        }
    }

    /// A file on both sides that the rule has not met before (FR-012a): equal content is adopted,
    /// other content makes a conflict copy.
    pub(super) fn first_meeting(&mut self, path: &str) {
        let inputs = self.inputs;
        let (Some(source), Some(target)) =
            (inputs.source.files.get(path), inputs.target.files.get(path))
        else {
            return;
        };
        if source.size != target.size {
            self.conflict(path);
            return;
        }
        let source_hash = self.need_hash(SyncRuleSide::Source, path);
        let target_hash = self.need_hash(SyncRuleSide::Target, path);
        match (source_hash, target_hash) {
            (Some(source_hash), Some(target_hash)) if source_hash == target_hash => {
                self.push(Step::Adopt {
                    path: path.to_owned(),
                    hash: source_hash,
                })
            }
            (Some(_), Some(_)) => self.conflict(path),
            // The run reads the hashes and plans again.
            _ => {}
        }
    }

    /// Different versions on both sides: one-way, the target's goes aside; two-way, see
    /// [`Self::both_changed`].
    pub(super) fn conflict(&mut self, path: &str) {
        if self.inputs.rule.direction == SyncRuleDirection::Both {
            self.both_changed(path);
        } else {
            self.aside_and_copy(path);
        }
    }

    /// The target's version moves to a conflict name; then the source's version is copied.
    pub(super) fn aside_and_copy(&mut self, path: &str) {
        let aside = (self.inputs.conflict_name)(path, &[]);
        self.push(Step::Aside {
            side: SyncRuleSide::Target,
            path: path.to_owned(),
            to: aside,
        });
        self.push(Step::Copy {
            from: SyncRuleSide::Source,
            path: path.to_owned(),
            replaces: false,
        });
    }

    pub(super) fn deleted_at_source(&mut self, path: &str) {
        self.deleted(SyncRuleSide::Target, path);
    }

    /// Deleted on the other side of `side`, unchanged on `side`: the delete mode decides (FR-019 to
    /// FR-021).
    pub(super) fn deleted(&mut self, side: SyncRuleSide, path: &str) {
        let path = path.to_owned();
        self.push(match self.inputs.rule.delete_mode {
            SyncRuleDeleteMode::Mirror => Step::Delete { side, path },
            SyncRuleDeleteMode::Keep => Step::Keep { path },
            SyncRuleDeleteMode::Ask => Step::Pending { side, path },
        });
    }

    pub(super) fn was(&self, side: SyncRuleSide, path: &str, row: Option<&StateRow>) -> Was {
        let known = row.and_then(|row| row.seen(side));
        match (self.listing(side).files.get(path), known) {
            (Some(facts), Some(seen)) if same(facts, seen) => Was::Same,
            (Some(_), Some(_)) => Was::Changed,
            (Some(_), None) => Was::New,
            (None, Some(_)) => Was::Gone,
            (None, None) => Was::Never,
        }
    }

    pub(super) fn copy(&mut self, from: SyncRuleSide, path: &str, replaces: bool) {
        self.push(Step::Copy {
            from,
            path: path.to_owned(),
            replaces,
        });
    }
}
