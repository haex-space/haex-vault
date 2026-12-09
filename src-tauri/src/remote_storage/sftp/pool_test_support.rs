//! What only the tests need of `pool`: helpers that are no part of the app.

use super::*;

impl Pool {
    /// How many sessions are open (tests).
    pub fn open_sessions(&self) -> usize {
        let mut lanes = self.lanes.lock().expect("pool");
        Self::sweep(&mut lanes);
        lanes.values().map(|lane| lane.sessions.len()).sum()
    }
}
