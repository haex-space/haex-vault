//! Watching the local place of a rule (research R8): the watcher of the file browser, recursive,
//! links not followed; the control loop waits until the place is quiet. Not on iOS. A file rule watches
//! its one file (spec 074 research R7).

use std::sync::Arc;

use super::model::{SyncRule, SyncRuleDirection, SyncRulePlace, SyncRuleSide};
use super::place_file::split_file_path;
use crate::files::SourceRef;

/// Watches `place` when it is a folder of this device; `notify` hears each batch of changes.
pub fn watch_place(
    place: &SyncRulePlace,
    notify: Arc<dyn Fn() + Send + Sync>,
) -> Option<Box<dyn Send>> {
    if place.location != SourceRef::Device {
        return None;
    }
    #[cfg(not(target_os = "ios"))]
    {
        let root = std::path::Path::new(&place.path);
        // A run opens every folder it lists, so reads would make it wake itself.
        match crate::files::local::watch::watch_folder(root, true, move |changes| {
            if changes.iter().any(|change| change.writes()) {
                notify();
            }
        }) {
            Ok(watch) => Some(Box::new(watch)),
            Err(error) => {
                log::warn!("file_sync: a place cannot be watched: {error}");
                None
            }
        }
    }
    #[cfg(target_os = "ios")]
    {
        let _ = notify;
        None
    }
}

/// Watches the one file `name` in `parent` when it lies on this device (spec 074 research R7): the
/// parent folder, not recursively, and `notify` hears only a batch with a change of that file. A write in
/// place and a new file renamed over it both report the file's own name, so an editor that replaces the
/// file is heard, and a sibling is not.
pub fn watch_file(
    location: &SourceRef,
    parent: &str,
    name: &str,
    notify: Arc<dyn Fn() + Send + Sync>,
) -> Option<Box<dyn Send>> {
    if *location != SourceRef::Device {
        return None;
    }
    #[cfg(not(target_os = "ios"))]
    {
        let name = std::ffi::OsString::from(name);
        match crate::files::local::watch::watch_folder(
            std::path::Path::new(parent),
            false,
            move |changes| {
                // A run reads the file itself, so reads are no change.
                if changes.iter().any(|change| {
                    change.writes() && change.path.file_name() == Some(name.as_os_str())
                }) {
                    notify();
                }
            },
        ) {
            Ok(watch) => Some(Box::new(watch)),
            Err(error) => {
                log::warn!("file_sync: a file cannot be watched: {error}");
                None
            }
        }
    }
    #[cfg(target_os = "ios")]
    {
        let _ = (parent, name, notify);
        None
    }
}

/// The watches of `rule`: a one-way rule changes when its source does, a two-way rule when either
/// place does. `None` when a place on this device cannot be watched, so it is tried again.
pub fn watch_sides(rule: &SyncRule, notify: Arc<dyn Fn() + Send + Sync>) -> Option<Box<dyn Send>> {
    let source = watch_side(rule, SyncRuleSide::Source, Arc::clone(&notify));
    if rule.direction != SyncRuleDirection::Both {
        return source;
    }
    let target = watch_side(rule, SyncRuleSide::Target, notify);
    let failed = |side, watched: bool| !watched && rule.place(side).location == SourceRef::Device;
    if failed(SyncRuleSide::Source, source.is_some())
        || failed(SyncRuleSide::Target, target.is_some())
        || (source.is_none() && target.is_none())
    {
        return None;
    }
    Some(Box::new((source, target)))
}

/// A side of a rule as the watcher sees it: the folder of a folder rule, or for a file rule the one file
/// (the source file, and the copy in the target folder) (spec 074 research R7).
fn watch_side(
    rule: &SyncRule,
    side: SyncRuleSide,
    notify: Arc<dyn Fn() + Send + Sync>,
) -> Option<Box<dyn Send>> {
    if !rule.is_file_rule() {
        return watch_place(rule.place(side), notify);
    }
    let (source_folder, name) = split_file_path(&rule.source.location, &rule.source.path)?;
    let folder = match side {
        SyncRuleSide::Source => source_folder,
        SyncRuleSide::Target => rule.target.path.clone(),
    };
    watch_file(&rule.place(side).location, &folder, &name, notify)
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
