//! The name of an account of a subscription vendor (spec 128 research R5): the vendor's label, from
//! the second account on with a number that no other account of the vendor has. The number is part
//! of the stored name, so removing another account never changes it.

use std::collections::HashSet;

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use crate::storage::providers::{self as storage, Provider, ProviderKind};

/// `name` without a number at its end: "Claude Code 2" is an account of "Claude Code".
fn base_of(name: &str) -> &str {
    match name.rsplit_once(' ') {
        Some((base, number)) if number.parse::<u128>().is_ok() => base,
        _ => name,
    }
}

/// `requested` if no account has it, else its base with the number above the highest in use.
pub fn free_account_name(requested: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(requested) {
        return requested.to_owned();
    }
    let base = base_of(requested);
    let highest = taken
        .iter()
        .filter(|name| base_of(name) == base)
        .filter_map(|name| name.rsplit_once(' ')?.1.parse::<u128>().ok())
        .max()
        .unwrap_or(1)
        .max(1);
    if let Some(next) = highest.checked_add(1) {
        let name = format!("{base} {next}");
        if !taken.contains(&name) {
            return name;
        }
    }
    // At u128::MAX, scan a bounded set of low numbers. There are more candidates than taken
    // names, so at least one is free and the result cannot duplicate an existing account.
    let through = taken.len() as u128 + 2;
    (2..=through)
        .map(|number| format!("{base} {number}"))
        .find(|name| !taken.contains(name))
        .unwrap_or_else(|| format!("{base} {}", taken.len() as u128 + 3))
}

/// The new names of the accounts that carry a name an older account of the same vendor has, which a
/// sync of two devices leaves behind. The oldest keeps the name. The same rows give the same result
/// on every device.
pub fn renamed_duplicates(providers: &[Provider]) -> Vec<(Uuid, String)> {
    let mut accounts: Vec<&Provider> = providers
        .iter()
        .filter(|provider| provider.kind == ProviderKind::CliDelegate)
        .collect();
    accounts.sort_by_key(|account| (account.created_at, account.id));

    let mut renamed = Vec::new();
    let mut vendors: Vec<&Option<String>> = accounts.iter().map(|a| &a.adapter).collect();
    vendors.sort();
    vendors.dedup();
    for vendor in vendors {
        let of_vendor = || accounts.iter().filter(|a| &a.adapter == vendor);
        // Every stored name is taken, so that a new number never lands on a later account's name.
        let mut taken: HashSet<String> = of_vendor().map(|a| a.name.clone()).collect();
        let mut kept = HashSet::new();
        for account in of_vendor() {
            if kept.insert(account.name.as_str()) {
                continue;
            }
            let name = free_account_name(&account.name, &taken);
            taken.insert(name.clone());
            renamed.push((account.id, name));
        }
    }
    renamed
}

/// Gives every account in `providers` the name it is shown under.
pub fn resolve(providers: &mut [Provider]) {
    for (id, name) in renamed_duplicates(providers) {
        if let Some(provider) = providers.iter_mut().find(|p| p.id == id) {
            provider.name = name;
        }
    }
}

/// Stores those names, so that they stay when another account is removed. Returns how many rows
/// changed; every device computes the same ones.
pub fn store_resolved_names(tx: &mut CrdtTransaction<'_>) -> haex_crdt::Result<usize> {
    let renamed = renamed_duplicates(&storage::list_providers(tx)?);
    for (id, name) in &renamed {
        tx.execute(
            "UPDATE providers SET name = ?1 WHERE id = ?2",
            params![name, id.to_string()],
        )?;
    }
    Ok(renamed.len())
}

#[cfg(test)]
#[path = "account_names_tests.rs"]
mod tests;
