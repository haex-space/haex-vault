//! SQL of migration `0079_contacts_kept_apart` (spec 119 FR-008): the pairs of contacts the person
//! said are two people, so the search for duplicates does not offer them again.
//!
//! The table is device-local (`_no_sync`): it holds a decision about what a screen asks, not data
//! of the address book, and a new CRDT table would raise
//! [`super::migrations::HAEX_TRIGGER_VERSION`] and stop devices of different versions from syncing.
//! `keys_digest` is a digest of the names, numbers and addresses of both contacts when the person
//! decided; a change of either contact makes the pair worth asking about again.

/// The migration `0079_contacts_kept_apart`; registered in [`super::migrations::haex_migration_source`].
pub const CONTACTS_KEPT_APART_0079: &str = r#"CREATE TABLE haex_contacts_kept_apart_no_sync (
  first_contact TEXT NOT NULL,
  second_contact TEXT NOT NULL,
  keys_digest TEXT NOT NULL,
  decided_at TEXT NOT NULL,
  PRIMARY KEY (first_contact, second_contact)
);"#;
