//! Tests for the profile rights commands.

use super::set_rights_if_current;
use crate::agent_profiles::test_support::vault;
use crate::agent_profiles::STANDARD_PROFILE_ID;
use crate::mcp_server::grants::OperateLevel;

#[tokio::test]
async fn a_stale_full_rights_snapshot_cannot_restore_revoked_knowledge_access() {
    let vault = vault();
    let profile = STANDARD_PROFILE_ID;
    let initial = vault
        .db
        .read(move |q| crate::agent_profiles::resolve::profile_rights(q, profile))
        .await
        .expect("initial rights");

    let mut enabled = initial.clone();
    enabled
        .operate
        .insert("knowledge.read".to_owned(), OperateLevel::Write);
    crate::mcp_server::grants::validate(&enabled).expect("valid rights");
    assert!(vault
        .db
        .write(move |tx| set_rights_if_current(tx, profile, &initial, &enabled))
        .await
        .expect("grant knowledge"));

    let enabled = vault
        .db
        .read(move |q| crate::agent_profiles::resolve::profile_rights(q, profile))
        .await
        .expect("enabled rights");
    let mut revoked = enabled.clone();
    revoked.operate.remove("knowledge.read");
    let enabled_for_revoke = enabled.clone();
    assert!(vault
        .db
        .write(move |tx| set_rights_if_current(tx, profile, &enabled_for_revoke, &revoked))
        .await
        .expect("revoke knowledge"));

    let mut stale_unrelated_edit = enabled.clone();
    stale_unrelated_edit
        .operate
        .insert("chat.write".to_owned(), OperateLevel::Write);
    assert!(!vault
        .db
        .write(move |tx| set_rights_if_current(tx, profile, &enabled, &stale_unrelated_edit))
        .await
        .expect("reject stale save"));

    let current = vault
        .db
        .read(move |q| crate::agent_profiles::resolve::profile_rights(q, profile))
        .await
        .expect("rights after stale save");
    assert!(!current.operate.contains_key("knowledge.read"));
}
