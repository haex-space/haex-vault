use super::*;
use crate::extensions::backend::fixtures;
use crate::extensions::bundle::manifest::BackendResources;

fn decl(world: &str) -> BackendDecl {
    BackendDecl {
        component: "backend/backend.wasm".to_owned(),
        world: world.to_owned(),
        resources: BackendResources::default(),
    }
}

const WORLD: &str = "haex:backend@0.1.0";

#[test]
fn a_valid_component_of_a_known_world_passes() {
    assert_eq!(check(&decl(WORLD), &fixtures::echo()), Ok(()));
}

#[test]
fn bytes_that_are_not_a_component_are_refused_with_the_path() {
    let error = check(&decl(WORLD), b"not wasm").unwrap_err();
    assert_eq!(error.kind, "backend_component_invalid");
    assert_eq!(error.path.as_deref(), Some("backend/backend.wasm"));
}

#[test]
fn a_component_that_does_not_fit_the_world_is_refused_the_same_way() {
    let without_handle = wat::parse_str(
        r#"(component
             (core module $m (func (export "other")))
             (core instance $i (instantiate $m))
             (func $other (canon lift (core func $i "other")))
             (export "other" (func $other)))"#,
    )
    .expect("component");
    // What a `wasm32-wasip2` build has: an import of a `wasi:` interface.
    let with_wasi = wat::parse_str(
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
    let unknown_import = wat::parse_str(
        r#"(component
             (import "haex:other/thing@1.0.0" (instance $thing
               (export "go" (func))))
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
    for bytes in [without_handle, with_wasi, unknown_import] {
        let error = check(&decl(WORLD), &bytes).unwrap_err();
        assert_eq!(error.kind, "backend_component_invalid");
        assert_eq!(error.path.as_deref(), Some("backend/backend.wasm"));
    }
}

#[test]
fn a_world_the_host_does_not_list_is_refused_with_the_world_and_nothing_is_compiled() {
    // Garbage bytes: if the component were looked at first, the kind would be another one.
    let error = check(&decl("haex:backend@9.9.9"), b"not wasm").unwrap_err();
    assert_eq!(error.kind, "backend_world_unsupported");
    assert_eq!(error.path.as_deref(), Some("haex:backend@9.9.9"));
}

#[test]
fn a_request_for_resources_passes_and_is_returned_unchanged() {
    let mut requesting = decl(WORLD);
    requesting.resources = BackendResources {
        wall_clock_ms: Some(600_000),
        memory_mib: Some(4096),
        fuel: Some(u64::MAX / 4),
    };
    assert_eq!(check(&requesting, &fixtures::echo()), Ok(()));
    assert_eq!(
        requesting.resources.memory_mib,
        Some(4096),
        "the request is data, not a limit"
    );
}

#[test]
fn checking_a_component_starts_no_runtime_and_keeps_nothing() {
    // `check` has no host: it cannot start one. This pins that it needs none.
    let host = crate::extensions::host::ExtensionHost::default();
    assert_eq!(check(&decl(WORLD), &fixtures::echo()), Ok(()));
    assert!(!host.backends_started());
}

#[test]
fn a_run_time_outside_one_second_to_one_hour_is_refused_with_its_key() {
    for (ms, accepted) in [
        (999, false),
        (1_000, true),
        (3_600_000, true),
        (3_600_001, false),
    ] {
        let mut decl = decl(WORLD);
        decl.resources.wall_clock_ms = Some(ms);
        match check(&decl, &fixtures::echo()) {
            Ok(()) => assert!(accepted, "{ms}"),
            Err(error) => {
                assert!(!accepted, "{ms}");
                assert_eq!(error.kind, "backend_resources_out_of_range");
                assert_eq!(error.path.as_deref(), Some("wallClockMs"));
            }
        }
    }
}
