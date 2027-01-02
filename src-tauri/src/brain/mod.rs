//! haex-brain inside the vault: knowledge-grounded experts (haex-brain spec 001). The brain's data
//! lives in the vault database; its schema comes from the `brain-store` crate.

#[cfg(test)]
mod access_tests;
pub mod commands;
pub mod fetch_once;
pub mod migration;
pub mod model_port;
pub mod ports;
pub mod preview;
pub mod removal;
pub mod search_index;
pub mod settings;
pub mod sources;
pub mod startup;
#[cfg(test)]
mod test_app;
pub mod tools;
pub mod wiki;
