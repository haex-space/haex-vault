//! The groups of a page in steps, each applied in a transaction of its own (spec 024, spec 118).
//! Part of [`super`].

use std::ops::Range;

use haex_crdt::ColumnChange;
use uuid::Uuid;

/// The registry tables whose groups decide how later groups of an extension are held: a removal
/// of an extension (`purge_hlc`) and the migrations of a newer version.
const REGISTRY_TABLES: [&str; 2] = ["extensions", "extension_migrations"];

/// One complete transaction group, from one origin.
#[derive(Debug, Clone)]
pub(super) struct Group {
    pub origin: Uuid,
    pub hlc: String,
    pub columns: Vec<ColumnChange>,
    /// Bytes in the page stream.
    pub wire_bytes: u64,
}

impl Group {
    /// Whether the group writes the registry of extensions.
    fn writes_registry(&self) -> bool {
        self.columns
            .iter()
            .any(|c| REGISTRY_TABLES.contains(&c.table_name.as_str()))
    }
}

/// Splits `groups` into steps of at most `size` groups, each applied in a transaction of its
/// own, so a close waits for one step at most ([`super::Inbox::receive`]). A step also ends early,
/// after a group that writes the registry of extensions: haex-crdt classifies a call's groups before it
/// writes any of them, and the holds of an extension depend on what that group wrote (its
/// removal, the migrations of a newer version). The next step reads it
/// ([`crate::sync::hold_policy`]).
pub(super) fn steps(groups: &[Group], size: usize) -> Vec<Range<usize>> {
    let mut steps = Vec::new();
    let mut start = 0;
    for (i, group) in groups.iter().enumerate() {
        if i + 1 - start >= size || group.writes_registry() {
            steps.push(start..i + 1);
            start = i + 1;
        }
    }
    if start < groups.len() {
        steps.push(start..groups.len());
    }
    steps
}
