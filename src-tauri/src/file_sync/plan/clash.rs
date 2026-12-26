//! A path that is a file on one side and a folder on the other (spec 061 edge cases): nothing is
//! written over, the newer side keeps the name and the other one moves to a conflict name. A
//! one-way rule's source keeps it.

use super::super::model::{SyncRuleDeleteMode, SyncRuleDirection, SyncRuleSide};
use super::{skipped_in, Planner, Step, Was};

impl<'i, 'p> Planner<'i, 'p> {
    /// Clears the way for every such path. The steps returned run before all others, since the
    /// folder or the file that follows needs the name.
    pub(super) fn clashes(&mut self) -> Vec<Step> {
        let mut first = Vec::new();
        for side in [SyncRuleSide::Source, SyncRuleSide::Target] {
            let (here, there) = (self.listing(side), self.listing(side.other()));
            for (path, facts) in &here.files {
                if !there.folders.contains(path)
                    || there.files.contains_key(path)
                    || here.folders.contains(path)
                    || self.excluded(path)
                    || self.inputs.exclusions.excludes(path, true)
                    || skipped_in(here, path)
                    || skipped_in(there, path)
                {
                    continue;
                }
                self.clash(side, path, facts.mtime_ms, &mut first);
            }
        }
        first
    }

    /// `path` is a file on `side`, written at `mtime_ms`, and a folder on the other side.
    fn clash(&mut self, side: SyncRuleSide, path: &str, mtime_ms: i64, first: &mut Vec<Step>) {
        let rule = self.inputs.rule;
        let both = rule.direction == SyncRuleDirection::Both;
        let row = self.state.get(path).copied();
        self.done.insert(path.to_owned());
        // The unchanged file was deleted where the folder is now: mirrored as any deletion.
        if rule.delete_mode == SyncRuleDeleteMode::Mirror
            && (both || side == SyncRuleSide::Target)
            && self.was(side, path, row) == Was::Same
            && row.is_some_and(|row| !row.kept && row.seen(side.other()).is_some())
        {
            first.push(Step::Delete {
                side,
                path: path.to_owned(),
            });
            return;
        }
        let below = format!("{path}/");
        let folder_side = self.listing(side.other());
        let winner = if both {
            // A folder is as new as its newest file.
            let newest = folder_side
                .files
                .iter()
                .filter(|(file, _)| file.starts_with(&below))
                .map(|(_, facts)| facts.mtime_ms)
                .max();
            if newest.is_some_and(|newest| newest > mtime_ms) {
                side.other()
            } else {
                side
            }
        } else {
            SyncRuleSide::Source
        };
        first.push(Step::Aside {
            side: winner.other(),
            path: path.to_owned(),
            to: (self.inputs.conflict_name)(path, &[]),
        });
        if winner == side {
            // The folder goes aside with all it holds; none of that was deleted by anyone.
            let moved: Vec<String> = folder_side
                .files
                .keys()
                .map(String::as_str)
                .chain(self.state.keys().copied())
                .filter(|file| file.starts_with(&below))
                .map(str::to_owned)
                .collect();
            for file in moved {
                if self.done.insert(file.clone()) && self.state.contains_key(file.as_str()) {
                    self.push(Step::Forget { path: file });
                }
            }
            self.copy(side, path, false);
        } else if row.is_some() {
            self.push(Step::Forget {
                path: path.to_owned(),
            });
        }
    }
}
