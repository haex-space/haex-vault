//! Planning around files that moved or were excluded since the last success, and the folders the target lacks.

use super::super::model::SyncRuleSide;
use super::super::store::StateRow;
use super::{same, skipped_in, Planner, Step};

impl<'i, 'p> Planner<'i, 'p> {
    /// A file excluded since the last success stays as it is on both sides and drops from the state,
    /// so it is new to the rule once the exclusion goes (FR-040).
    pub(super) fn forget_excluded(&mut self) {
        let excluded: Vec<String> = self
            .state
            .keys()
            .filter(|path| self.excluded(path))
            .map(|path| (*path).to_owned())
            .collect();
        for path in excluded {
            self.push(Step::Forget { path });
        }
    }

    /// Folders of the source that the target lacks, also empty ones (research R3).
    pub(super) fn folders(&mut self) {
        let inputs = self.inputs;
        for folder in &inputs.source.folders {
            if !inputs.exclusions.excludes(folder, true)
                && !inputs.target.folders.contains(folder)
                && !skipped_in(inputs.target, folder)
            {
                self.push(Step::Folder {
                    side: SyncRuleSide::Target,
                    path: folder.clone(),
                });
            }
        }
    }

    /// Files that moved on `side` (FR-009): gone from their known path, new at a path with the same
    /// size and time, and the content confirmed by the hash the state holds. Without that hash, or
    /// with more than one match, they are a new and a deleted file.
    pub(super) fn moves(&mut self, side: SyncRuleSide) {
        let (here, there) = (self.listing(side), self.listing(side.other()));
        let vanished: Vec<&StateRow> = self
            .state
            .values()
            .copied()
            .filter(|row| row.seen(side).is_some() && !here.files.contains_key(&row.path))
            .filter(|row| !self.excluded(&row.path) && !self.done.contains(&row.path))
            .filter(|row| !skipped_in(here, &row.path))
            .collect();
        for row in vanished {
            let (Some(seen), Some(hash)) = (row.seen(side), row.hash.as_deref()) else {
                continue;
            };
            // The other side must still hold the old file as the rule left it, and not the new
            // path yet.
            let other_kept = match (there.files.get(&row.path), row.seen(side.other())) {
                (Some(facts), Some(seen_there)) => same(facts, seen_there),
                _ => false,
            };
            if !other_kept {
                continue;
            }
            let candidates: Vec<&String> = here
                .files
                .iter()
                .filter(|(path, facts)| {
                    same(facts, seen)
                        && !self.done.contains(path.as_str())
                        && !self.excluded(path)
                        && self
                            .state
                            .get(path.as_str())
                            .is_none_or(|known| known.seen(side).is_none())
                        && !there.files.contains_key(path.as_str())
                        && !skipped_in(there, path)
                })
                .map(|(path, _)| path)
                .collect();
            let mut confirmed = Vec::new();
            for path in candidates {
                if let Some(found) = self.need_hash(side, path) {
                    if found == hash {
                        confirmed.push(path.clone());
                    }
                }
            }
            if let [to] = confirmed.as_slice() {
                self.done.insert(row.path.clone());
                self.done.insert(to.clone());
                self.push(Step::Move {
                    side: side.other(),
                    from: row.path.clone(),
                    to: to.clone(),
                });
            }
        }
    }
}
