//! The self-test as the owner of its kind in the registry of spec 112 (T009): a deletion of the
//! results waits while a run is writing them.

use haex_crdt::rusqlite::{self, Connection};

use super::extension_buffers::buffer_tables;
use super::guard::RUN;
use crate::local_data::owner::Owner;

pub struct SelfTestOwner;

impl Owner for SelfTestOwner {
    fn busy(&self) -> Option<String> {
        RUN.active()
            .map(|run_id| format!("a self-test run is in progress ({run_id}); stop it or wait"))
    }

    /// Results a run left in the tables of extensions go with all results (spec 111 SC-014).
    fn extra_tables(&self, conn: &Connection) -> rusqlite::Result<Vec<String>> {
        buffer_tables(conn)
    }
}
