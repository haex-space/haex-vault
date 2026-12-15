//! Why one device list is not valid among the lists a vault holds, as one line for an error
//! message (spec 118 FR-016, spec 106 T046).
//!
//! A new device checks the list that makes it part of the vault against the lists its snapshot
//! carried. When that fails, "not valid" alone does not say whether the base list never arrived,
//! failed its own check, or breaks a rule against the new list. Counts, generations and the name
//! of the rule only: no hash, no key, no device.

use super::*;

/// How many generations the line names before it only counts.
const MAX_GENERATIONS: usize = 12;

/// The reason `hash` is not among the valid lists of `rows`, in words.
pub fn explain(rows: &[StoredList], vault_pubkey: &[u8; 32], hash: &[u8; 32]) -> String {
    let own_checks: Vec<Result<SignedList, ListError>> =
        rows.iter().map(|row| row.check(vault_pubkey)).collect();
    let passing = own_checks.iter().filter(|check| check.is_ok()).count();
    let valid = valid_lists(rows, vault_pubkey);
    format!(
        "lists in the snapshot: {} ({}); passing their own check: {passing}; valid together: {}; \
         the new list: {}",
        rows.len(),
        generations(rows),
        valid.len(),
        new_list(rows, &own_checks, &valid, hash),
    )
}

/// `generations 1, 2, 5`, or the first few and a count.
fn generations(rows: &[StoredList]) -> String {
    let mut all: Vec<i64> = rows.iter().map(|row| row.generation).collect();
    all.sort_unstable();
    if all.is_empty() {
        return "none".to_string();
    }
    let shown: Vec<String> = all
        .iter()
        .take(MAX_GENERATIONS)
        .map(i64::to_string)
        .collect();
    let more = all.len().saturating_sub(MAX_GENERATIONS);
    if more == 0 {
        format!("generations {}", shown.join(", "))
    } else {
        format!("generations {} and {more} more", shown.join(", "))
    }
}

/// What is wrong with the list `hash`, or that nothing is.
fn new_list(
    rows: &[StoredList],
    own_checks: &[Result<SignedList, ListError>],
    valid: &BTreeMap<[u8; 32], SignedList>,
    hash: &[u8; 32],
) -> String {
    let checked_of = |wanted: &[u8; 32]| {
        rows.iter()
            .zip(own_checks)
            .find(|(row, _)| row.hash.as_slice() == wanted)
            .map(|(_, check)| check)
    };
    let signed = match checked_of(hash) {
        None => return "it is not stored".to_string(),
        Some(Err(error)) => return format!("it fails its own check: {error}"),
        Some(Ok(signed)) => signed,
    };
    let generation = signed.list.generation;
    if valid.contains_key(hash) {
        return format!("generation {generation}, valid");
    }
    let Some(base_hash) = signed.list.base_list_hash else {
        return format!(
            "generation {generation}, no base list, but it breaks a rule of a first list"
        );
    };
    let base = match checked_of(&base_hash) {
        None => "its base list is not among the stored lists".to_string(),
        Some(Err(error)) => format!("its base list fails its own check: {error}"),
        Some(Ok(base)) if !valid.contains_key(&base.hash) => format!(
            "its base list (generation {}) is stored but not valid itself",
            base.list.generation
        ),
        Some(Ok(_)) => match base_rules(&signed.list, valid) {
            Err(error) => format!("its base list is valid, but the rules fail: {error}"),
            Ok(()) => "its base list is valid and the rules hold".to_string(),
        },
    };
    format!("generation {generation}, {base}")
}

#[cfg(test)]
#[path = "device_list_diagnosis_tests.rs"]
mod tests;
