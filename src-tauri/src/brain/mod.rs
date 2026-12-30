//! haex-brain inside the vault: knowledge-grounded experts (haex-brain spec 001). The brain's data
//! lives in the vault database; its schema comes from the `brain-store` crate.

pub mod commands;
pub mod fetch_once;
pub mod migration;
pub mod model_port;
pub mod ports;
pub mod preview;
pub mod removal;
pub mod settings;
pub mod sources;
pub mod startup;
pub mod tools;
