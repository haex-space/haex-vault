//! Tests of the `memory` suite (spec 111 T027): a measurement against the target of spec 109.

use std::sync::Arc;

use super::memory::{suite, GROWTH_TARGET_MIB};
use super::Env;
use crate::selftest::suite::{Outcome, Progress};

fn env(scratch: &std::path::Path) -> Env {
    Env {
        scratch: scratch.to_path_buf(),
        big_file_bytes: 8 * 1024 * 1024,
        ..Env::default()
    }
}

async fn run(env: &Env) -> Outcome {
    let suite = suite(env);
    (suite.checks[0].run)(Progress::default()).await
}

#[tokio::test]
async fn reading_a_big_file_is_a_measurement_with_the_target_of_spec_109() {
    let dir = tempfile::tempdir().expect("scratch");
    match run(&env(dir.path())).await {
        Outcome::Measurement {
            value,
            unit,
            target,
        } => {
            assert_eq!(unit, "MiB");
            assert_eq!(target, Some(GROWTH_TARGET_MIB));
            assert!(value.is_finite() && value >= 0.0, "{value}");
            // A read in parts of an 8 MiB file does not take the whole file into memory.
            assert!(value < GROWTH_TARGET_MIB, "{value}");
        }
        // A system that does not report the memory of the process says so.
        Outcome::NotApplicable { .. } => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read_dir(dir.path()).expect("scratch").count(), 0);
}

#[tokio::test]
async fn too_little_room_skips_the_measurement_with_the_free_space() {
    let dir = tempfile::tempdir().expect("scratch");
    let mut env = env(dir.path());
    env.free_bytes = Arc::new(|_| Some(1024 * 1024));
    match run(&env).await {
        Outcome::Skipped { reason } => assert!(reason.contains("1 MiB"), "{reason}"),
        other => panic!("{other:?}"),
    }
}
