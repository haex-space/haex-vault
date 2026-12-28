//! The number of an unnamed account (spec 128 research R5).

use std::collections::HashSet;

use uuid::Uuid;

use super::*;
use crate::storage::providers::ProviderCapability;

fn taken(names: &[&str]) -> HashSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn account(id: u128, vendor: &str, name: &str, created_at: i64) -> Provider {
    Provider {
        id: Uuid::from_u128(id),
        kind: ProviderKind::CliDelegate,
        adapter: Some(vendor.to_owned()),
        name: name.to_owned(),
        base_url: None,
        credentials: None,
        created_at,
        capability: ProviderCapability::Chat,
        enabled: true,
        display_name: None,
    }
}

#[test]
fn the_first_account_has_the_vendors_name_and_the_next_ones_a_number() {
    assert_eq!(free_account_name("Claude Code", &taken(&[])), "Claude Code");
    assert_eq!(
        free_account_name("Claude Code", &taken(&["Claude Code"])),
        "Claude Code 2"
    );
}

#[test]
fn a_gap_is_not_filled_while_a_higher_number_is_in_use() {
    assert_eq!(
        free_account_name("Claude Code", &taken(&["Claude Code", "Claude Code 3"])),
        "Claude Code 4"
    );
}

#[test]
fn a_name_after_the_largest_u32_suffix_stays_unique() {
    assert_eq!(
        free_account_name("Work", &taken(&["Work", "Work 4294967295"])),
        "Work 4294967296"
    );
}

#[test]
fn equal_names_after_a_sync_are_numbered_by_age_and_then_id() {
    let rows = [
        account(2, "claude", "Claude Code", 5),
        account(1, "claude", "Claude Code", 5),
        account(3, "claude", "Claude Code", 1),
    ];
    assert_eq!(
        renamed_duplicates(&rows),
        [
            (Uuid::from_u128(1), "Claude Code 2".to_owned()),
            (Uuid::from_u128(2), "Claude Code 3".to_owned()),
        ]
    );
}

#[test]
fn a_duplicate_of_a_numbered_account_gets_the_next_number() {
    let rows = [
        account(1, "codex", "Codex", 1),
        account(2, "codex", "Codex 2", 2),
        account(3, "codex", "Codex 2", 3),
    ];
    assert_eq!(
        renamed_duplicates(&rows),
        [(Uuid::from_u128(3), "Codex 3".to_owned())]
    );
}

#[test]
fn accounts_of_different_vendors_may_share_a_name() {
    let rows = [
        account(1, "codex", "Work", 1),
        account(2, "claude", "Work", 2),
    ];
    assert!(renamed_duplicates(&rows).is_empty());
}
