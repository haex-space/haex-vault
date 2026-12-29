//! The bounds a call of an installed extension and of a development frame gets (spec 129, US1).

use std::time::{Duration, Instant};

use serde_json::json;

use super::effective::{device_total_ram, memory_ceiling, MIB};
use super::limits::RunBounds;
use super::test_support::{bundle, setup, setup_bundle};
use super::{bounds_of, call, fixtures};
use crate::extensions::bundle::manifest::BackendResources;
use crate::extensions::registry::backend_limits;

const REQUESTING: &str = r#"{"component":"backend/backend.wasm","world":"haex:backend@0.1.0","resources":{"wallClockMs":1000,"memoryMiB":128}}"#;

#[test]
fn a_call_runs_under_the_confirmed_request() {
    let s = setup_bundle(&bundle(&fixtures::forever(), Some(REQUESTING), "{}"));
    let bounds = bounds_of(&s.ctx);
    assert_eq!(bounds.wall_clock, Duration::from_secs(1));
    assert_eq!(
        bounds.memory_bytes as u64,
        (128 * MIB).min(memory_ceiling(device_total_ram()))
    );
    let start = Instant::now();
    assert!(call(&s.ctx, &json!({"operation": "go"})).is_err());
    assert!(start.elapsed() < Duration::from_secs(20));
}

#[test]
fn the_users_value_on_this_device_wins() {
    let s = setup_bundle(&bundle(&fixtures::echo(), Some(REQUESTING), "{}"));
    let values = BackendResources {
        wall_clock_ms: Some(7_000),
        ..BackendResources::default()
    };
    backend_limits::set(
        &s.vault,
        s.extension,
        s.ctx.device,
        values,
        device_total_ram(),
    )
    .expect("set");
    assert_eq!(bounds_of(&s.ctx).wall_clock, Duration::from_secs(7));
}

#[test]
fn an_extension_without_a_request_runs_under_the_defaults() {
    let s = setup(&fixtures::echo());
    assert_eq!(bounds_of(&s.ctx), RunBounds::DEFAULT);
}
