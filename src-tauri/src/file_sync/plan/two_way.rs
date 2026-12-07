//! Planning one path of a two-way rule, including the case where both sides changed.

use super::super::ignore::IGNORE_FILE;
use super::super::model::SyncRuleSide;
use super::super::place::split;
use super::{Planner, Step, Was};
use std::collections::BTreeSet;

impl<'i, 'p> Planner<'i, 'p> {
    /// One path of a two-way rule (FR-011 to FR-013).
    pub(super) fn both_ways(&mut self, path: &str) {
        use SyncRuleSide::{Source, Target};
        use Was::{Changed, Gone, Never, New, Same};
        let row = self.state.get(path).copied();
        let (source, target) = (self.was(Source, path, row), self.was(Target, path, row));
        // "Keep" left it on one side on purpose; it is not copied back (FR-020).
        if row.is_some_and(|row| row.kept)
            && matches!(
                (source, target),
                (Gone, Same | Changed) | (Same | Changed, Gone)
            )
        {
            return;
        }
        match (source, target) {
            (Same, Same) => {}
            (Changed, Same) => self.copy(Source, path, true),
            (Same, Changed) => self.copy(Target, path, true),
            (Changed, Changed) => self.both_changed(path),
            // Only on one side, or deleted on one and changed on the other (FR-013).
            (Same | Changed | New, Never) | (Changed | New, Gone) => self.copy(Source, path, false),
            (Never, Same | Changed | New) | (Gone, Changed | New) => self.copy(Target, path, false),
            (Same, Gone) => self.deleted(Source, path),
            (Gone, Same) => self.deleted(Target, path),
            (Gone | Never, Gone | Never) => self.push(Step::Forget {
                path: path.to_owned(),
            }),
            // On both sides and new to the state on at least one.
            (New, Same | Changed | New) | (Same | Changed, New) => self.first_meeting(path),
        }
    }

    /// Changed on both sides of a two-way rule (FR-012): the newer version keeps the name; the only
    /// comparison of times across sides. The exclusion file merges (FR-039).
    pub(super) fn both_changed(&mut self, path: &str) {
        let conflict_name = self.inputs.conflict_name;
        // A file rule has no exclusions (FR-010): a source named like the exclusion file is a plain file.
        if path == IGNORE_FILE && !self.inputs.rule.is_file_rule() {
            let aside_source = conflict_name(path, &[]);
            let aside_target = conflict_name(path, std::slice::from_ref(&aside_source));
            self.push(Step::MergeIgnore {
                aside_source,
                aside_target,
            });
            return;
        }
        let (Some(source), Some(target)) = (
            self.inputs.source.files.get(path),
            self.inputs.target.files.get(path),
        ) else {
            return;
        };
        let keep = if target.mtime_ms > source.mtime_ms {
            SyncRuleSide::Target
        } else {
            SyncRuleSide::Source
        };
        self.push(Step::Conflict {
            path: path.to_owned(),
            keep,
            aside: conflict_name(path, &[]),
        });
    }

    /// The folders a two-way copy goes into, where its side lacks them. A folder is not part of the
    /// state, so an empty one is not copied: a folder deleted on one side would come back.
    pub(super) fn parent_folders(&mut self) {
        let mut wanted = BTreeSet::new();
        for step in &self.plan.steps {
            if let Step::Copy { from, path, .. } = step {
                let (folder, _) = split(path);
                let to = from.other();
                if !folder.is_empty() && !self.listing(to).folders.contains(folder) {
                    wanted.insert((to, folder.to_owned()));
                }
            }
        }
        for (side, path) in wanted {
            self.push(Step::Folder { side, path });
        }
    }
}
