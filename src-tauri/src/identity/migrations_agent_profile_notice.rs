//! SQL of migration `0078_agent_profile_notice` (spec 083 PR N, FR-036, data-model.md "Migration to
//! one profile each"): the one-time notice that the update to one profile each changed the rights of
//! some agents or models.
//!
//! A `_no_sync` table: the notice is what this device's execution of the update found, so only the
//! device that deleted the membership rows records it (a device that receives the deletes by sync
//! does not), and its dismissal is local too. A row carries `vault_device_uuid`, so a vault file
//! copied to another device shows nothing of the first one.
//! [`super::migrations::HAEX_TRIGGER_VERSION`] rises with this change for another reason: a build
//! that still knows an active profile must not sync with the vault.

/// The migration `0078_agent_profile_notice`; registered in
/// [`super::migrations::haex_migration_source`].
///
/// `changed` is how many external agents and models have other rights after the update. The row is
/// deleted when the user dismisses the notice.
pub const AGENT_PROFILE_NOTICE_0078: &str = r#"CREATE TABLE haex_agent_profile_notice_no_sync (
  vault_device_uuid TEXT PRIMARY KEY NOT NULL,
  changed INTEGER NOT NULL
);"#;
