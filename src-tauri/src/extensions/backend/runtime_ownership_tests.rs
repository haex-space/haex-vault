//! Which compiled components stay in the cache when several calls or extensions use them.

use std::sync::{Arc, Barrier};

use uuid::Uuid;

use super::BackendRuntime;
use crate::extensions::backend::fixtures;
use crate::extensions::backend::limits::QueueBounds;
use crate::locks::lock_or_recover;

fn cached(runtime: &BackendRuntime, bytes: &[u8]) -> bool {
    lock_or_recover(&runtime.cache).contains_key(&BackendRuntime::hash_of(bytes))
}

#[test]
fn a_component_another_extension_uses_stays_cached() {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let (shared, rebuilt) = (fixtures::returns_text("1"), fixtures::returns_text("2"));
    let (installed, draft) = (Uuid::new_v4(), Uuid::new_v4());
    runtime.prepare_for(installed, &shared).expect("installed");
    runtime.prepare_latest(draft, &shared).expect("draft");

    runtime.prepare_latest(draft, &rebuilt).expect("rebuilt");
    assert!(cached(&runtime, &shared), "the installed one still uses it");

    runtime.prepare_latest(draft, &shared).expect("draft again");
    assert!(!cached(&runtime, &rebuilt), "nobody uses the other build");
    runtime.forget_extension(installed);
    assert!(cached(&runtime, &shared), "the draft still uses it");
    runtime.forget_extension(draft);
    assert!(!cached(&runtime, &shared));
}

#[test]
fn concurrent_calls_over_a_rebuild_leave_the_recorded_component_cached() {
    let runtime = Arc::new(BackendRuntime::new(QueueBounds::DEFAULT));
    let builds = [fixtures::returns_text("1"), fixtures::returns_text("2")];
    let draft = Uuid::new_v4();
    for _ in 0..100 {
        runtime.prepare_latest(draft, &builds[0]).expect("first");
        let start = Barrier::new(2);
        std::thread::scope(|scope| {
            for build in &builds {
                let (runtime, start) = (&runtime, &start);
                scope.spawn(move || {
                    start.wait();
                    runtime.prepare_latest(draft, build).expect("prepare");
                });
            }
        });
        let used = lock_or_recover(&runtime.owners)[&draft].clone();
        let cache = lock_or_recover(&runtime.cache);
        assert!(used.iter().all(|hash| cache.contains_key(hash)));
    }
}
