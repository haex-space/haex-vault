//! Instance lifecycle: create, open, close, list.
//!
//! Contract: `specs/001-frontend-onboarding/contracts/tauri-commands.md`.
//! One file per command mirrors the haex-vault 2.x (Legacy) convention.

pub mod cleanup;
pub mod close;
mod layout_adopt;
mod layout_lists;
pub mod layout_move;
pub mod link_vault;
pub mod lock_retry;
pub mod onboarding;
pub mod passphrase;
pub mod paths;
pub mod paused;
pub mod presence;
pub mod startup;
pub mod vault_config;
pub mod vault_id;
pub mod vault_lock;
pub mod vault_paths;

mod close_effects;
mod create;
mod delete;
mod events;
mod import;
mod info;
mod list;
mod open;
mod passphrase_change;
#[cfg(test)]
mod passphrase_change_tests;
mod reserve;
mod session_services;

pub use close::{close_instance, start_close, take_over_exit};
pub use create::{create_instance, create_instance_core, CreateInstanceArgs, CreateInstanceResult};
pub use delete::delete_instance;
pub(crate) use delete::remove_paused_vault;
pub use import::{import_instance, import_instance_core, ImportInstanceArgs};
pub use info::InstanceInfo;
pub use list::{active_instance_name, list_instances};
pub use lock_retry::retry_while_locked;
pub(crate) use open::open_and_start;
pub use open::{open_instance, open_instance_core, OpenInstanceArgs};
pub(crate) use passphrase_change::verify_current;
pub use passphrase_change::{
    change_vault_passphrase, change_vault_passphrase_core, ChangePassphraseArgs,
};
pub use presence::ProcessPresence;
pub use startup::cleanup_orphans_on_startup;

#[cfg(test)]
#[path = "open_tests.rs"]
mod open_tests;
#[cfg(test)]
mod paths_tests;
#[cfg(test)]
mod startup_tests;
