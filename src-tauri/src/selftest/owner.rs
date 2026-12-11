//! The self-test as the owner of its kind in the registry of spec 112 (T009): a deletion of the
//! results waits while a run is writing them.

use super::guard::RUN;
use crate::local_data::owner::Owner;

pub struct SelfTestOwner;

impl Owner for SelfTestOwner {
    fn busy(&self) -> Option<String> {
        RUN.active()
            .map(|run_id| format!("a self-test run is in progress ({run_id}); stop it or wait"))
    }
}
