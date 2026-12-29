//! Which agent profiles name a tag in their password rights (spec 100, FR-010).
//!
//! The rights of a profile reach entries by tag name, so merging two tags can widen what a profile
//! reaches: the entries that only carried the source then carry the target. The merge dialog asks
//! this before the user confirms. A profile names a tag through its tag list or the tag its new
//! entries get, compared by `fold` like every tag name; a profile that reaches every entry, or has
//! no password rights, names none.

use std::collections::BTreeSet;

use super::store;
use crate::mcp_server::grant_rows::rights_of;
use crate::passwords::ids::fold;
use crate::storage::query::Query;

/// The sorted, unique names of the profiles whose password rights name `tag_name`.
pub fn profiles_naming_tag(q: &mut impl Query, tag_name: &str) -> haex_crdt::Result<Vec<String>> {
    let wanted = fold(tag_name);
    let mut names = BTreeSet::new();
    for profile in store::profiles(q)? {
        // Row by row: several password rows apply as what they have in common, and merging two
        // tags can widen that, so every stored name counts.
        let named = store::rights_rows(q, profile.id)?.into_iter().any(|row| {
            rights_of([row]).passwords.is_some_and(|passwords| {
                passwords
                    .tags
                    .iter()
                    .flatten()
                    .chain(passwords.default_tag.iter())
                    .any(|name| fold(name) == wanted)
            })
        });
        if named {
            names.insert(profile.name);
        }
    }
    Ok(names.into_iter().collect())
}
