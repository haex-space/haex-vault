//! The name a share carries (spec 060 FR-011): user-provided name parts or display name first,
//! then a stable readable pair derived from the vault identity.

use super::envelope::NameParts;
use crate::contacts::card::received;
use crate::contacts::model::Head;

const GIVEN_NAMES: [&str; 32] = [
    "Amber", "Aspen", "Avery", "Briar", "Cedar", "Clover", "Ember", "Finch", "Flora", "Harbor",
    "Hazel", "Indigo", "Jasper", "Juniper", "Linden", "Marlow", "Meadow", "Mica", "Morgan",
    "North", "Olive", "Parker", "Quincy", "Robin", "Rowan", "Sage", "Silver", "Sky", "Sunny",
    "Taylor", "Vale", "Willow",
];

const FAMILY_NAMES: [&str; 32] = [
    "Badger",
    "Bear",
    "Bison",
    "Bluebird",
    "Crane",
    "Deer",
    "Dove",
    "Eagle",
    "Falcon",
    "Fox",
    "Heron",
    "Horse",
    "Kingfisher",
    "Koala",
    "Lark",
    "Lynx",
    "Marten",
    "Moose",
    "Otter",
    "Owl",
    "Panda",
    "Raven",
    "Robin",
    "Seal",
    "Sparrow",
    "Stag",
    "Swan",
    "Tiger",
    "Turtle",
    "Wolf",
    "Wren",
    "Yak",
];

fn present(part: &Option<String>) -> Option<String> {
    part.as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// The name of a share of a contact with `head` and the name parts that are there. `vault` is the
/// vault identity of the contact when it has one (the own one, or that of a stored card).
pub fn name_for(head: &Head, vault: Option<[u8; 32]>) -> (String, NameParts) {
    let mut parts = NameParts {
        prefix: present(&head.name_prefix),
        given: present(&head.given_name),
        middle: present(&head.middle_name),
        family: present(&head.family_name),
        suffix: present(&head.name_suffix),
    };
    let joined = [
        &parts.prefix,
        &parts.given,
        &parts.middle,
        &parts.family,
        &parts.suffix,
    ]
    .into_iter()
    .flatten()
    .cloned()
    .collect::<Vec<_>>()
    .join(" ");
    let display_name = present(&head.display_name);
    let display_name_is_address = vault.is_some_and(|vault| {
        display_name
            .as_deref()
            .is_some_and(|name| name == received::npub(&vault))
    });
    let generated = if joined.is_empty() && (display_name.is_none() || display_name_is_address) {
        vault.map(|vault| {
            let given = GIVEN_NAMES[usize::from(vault[0]) % GIVEN_NAMES.len()];
            let family = FAMILY_NAMES[usize::from(vault[1]) % FAMILY_NAMES.len()];
            (given, family)
        })
    } else {
        None
    };
    if let Some((given, family)) = generated {
        parts.given = Some(given.to_owned());
        parts.family = Some(family.to_owned());
    }
    let name = if !joined.is_empty() {
        joined
    } else if let Some(display_name) = display_name.filter(|_| !display_name_is_address) {
        display_name.to_owned()
    } else {
        [parts.given.as_deref(), parts.family.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    };
    (name, parts)
}

#[cfg(test)]
#[path = "name_tests.rs"]
mod tests;
