use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::extensions::backend::fixtures;
use crate::extensions::backend::limits::QueueBounds;

fn runtime() -> BackendRuntime {
    BackendRuntime::new(QueueBounds::DEFAULT)
}

#[test]
fn the_echo_component_is_accepted() {
    assert!(runtime().prepare(&fixtures::echo()).is_ok());
}

#[test]
fn bytes_that_are_not_a_component_are_invalid() {
    assert_eq!(
        runtime().prepare(b"not wasm").err(),
        Some(PrepareError::Invalid)
    );
    // A core module is WebAssembly, but not a component.
    let module = wat::parse_str("(module)").expect("module");
    assert_eq!(
        runtime().prepare(&module).err(),
        Some(PrepareError::Invalid)
    );
}

#[test]
fn a_component_without_handle_does_not_fit() {
    let component = wat::parse_str(
        r#"(component
             (core module $m (func (export "other")))
             (core instance $i (instantiate $m))
             (func $other (canon lift (core func $i "other")))
             (export "other" (func $other)))"#,
    )
    .expect("component");
    assert_eq!(
        runtime().prepare(&component).err(),
        Some(PrepareError::DoesNotFit)
    );
}

#[test]
fn a_handle_of_another_type_does_not_fit() {
    let component = wat::parse_str(
        r#"(component
             (core module $m (func (export "handle") (param i32) (result i32) (local.get 0)))
             (core instance $i (instantiate $m))
             (func $handle (param "n" u32) (result u32) (canon lift (core func $i "handle")))
             (export "handle" (func $handle)))"#,
    )
    .expect("component");
    assert_eq!(
        runtime().prepare(&component).err(),
        Some(PrepareError::DoesNotFit)
    );
}

#[test]
fn an_import_the_world_does_not_provide_does_not_fit() {
    let component = wat::parse_str(
        r#"(component
             (import "wasi:cli/stdout@0.2.0" (instance $stdout
               (export "get" (func (result u32)))))
             (core module $m
               (memory (export "memory") 1)
               (func (export "realloc") (param i32 i32 i32 i32) (result i32) (i32.const 0))
               (func (export "handle") (param i32 i32) (result i32) (i32.const 0)))
             (core instance $i (instantiate $m))
             (func $handle (param "invocation" string) (result (result string (error string)))
               (canon lift (core func $i "handle") (memory (core memory $i "memory")) (realloc (core func $i "realloc"))))
             (export "handle" (func $handle)))"#,
    )
    .expect("component");
    assert_eq!(
        runtime().prepare(&component).err(),
        Some(PrepareError::DoesNotFit)
    );
}

#[test]
fn the_same_bytes_are_compiled_once() {
    let runtime = runtime();
    let bytes = fixtures::echo();
    let first = runtime.prepare(&bytes).expect("first");
    let second = runtime.prepare(&bytes).expect("second");
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(runtime.compiled_count(), 1);
    runtime.prepare(&fixtures::counter()).expect("another");
    assert_eq!(runtime.compiled_count(), 2);
}

#[test]
fn forgetting_a_hash_makes_the_next_prepare_compile_again() {
    let runtime = runtime();
    let bytes = fixtures::echo();
    let first = runtime.prepare(&bytes).expect("first");
    runtime.forget(&first.hash);
    let second = runtime.prepare(&bytes).expect("second");
    assert!(!Arc::ptr_eq(&first, &second));
    assert_eq!(runtime.compiled_count(), 2);
}

#[test]
fn the_ticker_advances_the_epoch_and_stops_with_the_runtime() {
    let runtime = runtime();
    let before = runtime.epoch_ticks();
    std::thread::sleep(EPOCH_TICK * 6);
    let during = runtime.epoch_ticks();
    assert!(
        during > before,
        "the epoch advanced: {before} then {during}"
    );
    let ticks = runtime.ticks.clone();
    drop(runtime);
    let stopped = ticks.load(Ordering::Acquire);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(
        ticks.load(Ordering::Acquire),
        stopped,
        "no tick after the runtime was dropped"
    );
}
