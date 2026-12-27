//! Tag names above the limit of the vault are shortened before an import writes, so one long name
//! of a source does not stop the run. The full name stays as a custom field of the entry, and names
//! that become one are reported.

use std::collections::BTreeMap;

use super::{ImportModel, Problem};
use crate::passwords::ids::fold;
use crate::passwords::model::AttentionKind;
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

/// The names of the source behind each written tag: folded written name, then folded and spelled
/// name of the source.
type Sources = BTreeMap<String, BTreeMap<String, String>>;

fn note(sources: &mut Sources, names: &[String]) {
    for name in names {
        let short: String = name.trim().chars().take(MAX_TAG_NAME_CHARS).collect();
        sources
            .entry(fold(&short))
            .or_default()
            .entry(fold(name))
            .or_insert_with(|| name.clone());
    }
}

/// Bounds the tag names of `model`. The entries `skipped` are not written, so they merge no tags.
pub(super) fn bound_tags(model: &mut ImportModel, skipped: &[bool]) {
    let mut sources = Sources::new();
    for (item, _) in model.items.iter().zip(skipped).filter(|(_, skip)| !**skip) {
        note(&mut sources, &item.tags);
    }
    for names in sources.into_values().filter(|names| names.len() > 1) {
        let names: Vec<String> = names.into_values().collect();
        model
            .source_problems
            .push(Problem::field(AttentionKind::TagMerged, &names.join(", ")));
    }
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
