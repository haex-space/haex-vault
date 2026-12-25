//! Tag names above the limit of the vault are shortened before an import writes, so one long name
//! of a source does not stop the run. The full name stays as a custom field of the entry.

use super::ImportModel;
use crate::passwords::model::KeyValueInput;
use crate::passwords::snapshots::SnapshotKeyValue;
use crate::passwords::tags::MAX_TAG_NAME_CHARS;

/// The custom field that keeps the full name of a shortened tag.
const FULL_NAME_KEY: &str = "Tag (vollständig)";

/// Shortens every tag name of `names` above the limit and returns the full names.
fn shorten(names: &mut [String]) -> Vec<String> {
    let mut full = Vec::new();
    for name in names {
        if name.trim().chars().count() > MAX_TAG_NAME_CHARS {
            let short: String = name.trim().chars().take(MAX_TAG_NAME_CHARS).collect();
            full.push(std::mem::replace(name, short.trim_end().to_string()));
        }
    }
    full
}

pub(super) fn bound_tags(model: &mut ImportModel) {
    for item in &mut model.items {
        for full in shorten(&mut item.tags) {
            item.key_values.push(KeyValueInput {
                key: FULL_NAME_KEY.to_string(),
                value: Some(full),
            });
        }
        for state in &mut item.history {
            for full in shorten(&mut state.data.tag_names) {
                state.data.key_values.push(SnapshotKeyValue {
                    key: Some(FULL_NAME_KEY.to_string()),
                    value: Some(full),
                });
            }
        }
    }
    // The colour of a source belongs to the shortened name.
    for (name, _) in &mut model.tag_colors {
        shorten(std::slice::from_mut(name));
    }
}
