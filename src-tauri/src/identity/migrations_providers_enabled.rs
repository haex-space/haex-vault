//! SQL of the migrations `0080_providers_enabled` and `0081_providers_display_name` (spec 121
//! FR-013, FR-014): a provider can be switched off and can carry a name the person chose.
//!
//! `providers` is tracked by haex-crdt, so the new columns raise
//! [`super::migrations::HAEX_TRIGGER_VERSION`]. Every provider from before is switched on and has
//! no display name, so nothing changes for a vault that does not use the new switch. `enabled` is
//! 0 or 1; an empty or NULL `display_name` means the name the provider was given. One column per
//! migration: a migration is one statement.

/// The migration `0080_providers_enabled`; registered in
/// [`super::migrations::haex_migration_source`].
pub const PROVIDERS_ENABLED_0080: &str =
    "ALTER TABLE providers ADD COLUMN enabled INTEGER NOT NULL DEFAULT 1;";

/// The migration `0081_providers_display_name`; registered next to the one above.
pub const PROVIDERS_DISPLAY_NAME_0081: &str = "ALTER TABLE providers ADD COLUMN display_name TEXT;";
