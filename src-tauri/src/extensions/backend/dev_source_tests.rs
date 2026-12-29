//! The backend of a development frame: the component file in the project folder.

use std::path::Path;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use uuid::Uuid;

use crate::extensions::backend::error::InvocationError;
use crate::extensions::backend::limits::RunBounds;
use crate::extensions::backend::test_support::{
    events, public_key, setup, setup_pair, Setup, BACKEND, COMPONENT_PATH,
};
use crate::extensions::backend::{fixtures, run_call};
use crate::extensions::bridge::dispatch::{call, CallContext};
use crate::extensions::{dev, dev_clear};

/// The publisher key of the development version, not one of an installed extension.
const DRAFT: u8 = 121;

/// A development version registered in the vault of `s`, with a frame open.
struct Draft {
    project: tempfile::TempDir,
    id: Uuid,
    ctx: CallContext,
}

impl Draft {
    /// Registers a project whose manifest has the `backend` block `backend`; no component yet.
    fn load(s: &Setup, backend: Option<&str>) -> Self {
        let project = tempfile::tempdir().expect("folder");
        write_manifest(project.path(), backend);
        let device = s.ctx.device;
        s.vault
            .write_blocking(move |tx| dev::set_mode(tx, device, true).map_err(Into::into))
            .expect("developer mode");
        let id = dev::confirm(&s.vault, project.path(), vec![], device, 1).expect("load");
        let ctx = CallContext {
            session: s.ctx.host.frames.open_dev(id, "tab-dev", None),
            ..s.ctx.clone()
        };
        Self { project, id, ctx }
    }

    /// What the developer's build does: the component in the folder the server serves.
    fn build(&self, component: &[u8]) {
        let file = self.project.path().join("public").join(COMPONENT_PATH);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("folder");
        std::fs::write(file, component).expect("component");
    }

    fn run(&self) -> Result<Value, InvocationError> {
        self.run_with(&RunBounds::DEFAULT)
    }

    fn run_with(&self, bounds: &RunBounds) -> Result<Value, InvocationError> {
        run_call(&self.ctx, &json!({"operation": "go"}), bounds)
    }
}

fn write_manifest(project: &Path, backend: Option<&str>) {
    let mut manifest = json!({
        "name": "draft",
        "version": "0.1.0",
        "publicKey": public_key(DRAFT),
        "permissions": {},
    });
    if let Some(block) = backend {
        manifest["backend"] = serde_json::from_str(block).expect("block");
    }
    std::fs::create_dir_all(project.join("haextension")).expect("folder");
    std::fs::write(
        project.join("haextension/manifest.json"),
        manifest.to_string(),
    )
    .expect("manifest");
}

fn failure(outcome: Result<Value, InvocationError>) -> String {
    match outcome {
        Err(InvocationError::BackendFailure(message)) => message,
        other => panic!("not a backend failure: {other:?}"),
    }
}

#[test]
fn a_development_frame_runs_the_component_of_its_project() {
    let s = setup(&fixtures::returns_text("\"installed\""));
    let draft = Draft::load(&s, Some(BACKEND));
    draft.build(&fixtures::returns_text("\"draft\""));
    let answer = call(
        &draft.ctx,
        "extension_backend_call",
        &json!({"operation": "go"}),
    );
    assert_eq!(answer.expect("runs"), json!("draft"));
}

#[test]
fn a_rebuilt_component_runs_on_the_next_call_and_the_old_one_is_dropped() {
    let s = setup(&fixtures::echo());
    let draft = Draft::load(&s, Some(BACKEND));
    let compiled = || s.ctx.host.backends().compiled_count();
    for (text, count) in [("1", 1), ("1", 1), ("2", 2), ("1", 3)] {
        draft.build(&fixtures::returns_text(text));
        let expected: Value = serde_json::from_str(text).expect("json");
        assert_eq!(draft.run(), Ok(expected));
        assert_eq!(compiled(), count, "after a build that returns {text}");
    }
}

#[test]
fn a_project_without_a_backend_block_has_no_backend() {
    let s = setup(&fixtures::echo());
    let draft = Draft::load(&s, None);
    draft.build(&fixtures::echo());
    assert_eq!(draft.run(), Err(InvocationError::NoBackend));
    assert!(!s.ctx.host.backends_started(), "nothing was started for it");
}

#[test]
fn a_component_that_cannot_run_says_why() {
    let s = setup(&fixtures::echo());
    let draft = Draft::load(&s, Some(BACKEND));
    assert!(failure(draft.run()).contains("no component file"));

    draft.build(b"not a component");
    assert!(failure(draft.run()).contains("not a valid component"));

    draft.build(&fixtures::echo());
    let tight = RunBounds {
        max_component: fixtures::echo().len() - 1,
        ..RunBounds::DEFAULT
    };
    assert!(failure(draft.run_with(&tight)).contains("too large"));

    write_manifest(
        draft.project.path(),
        Some(&BACKEND.replace("@0.1.0", "@9.0.0")),
    );
    assert!(failure(draft.run()).contains("interface version"));
}

#[test]
fn a_component_that_is_a_folder_is_no_component_file() {
    let s = setup(&fixtures::echo());
    let draft = Draft::load(&s, Some(BACKEND));
    std::fs::create_dir_all(draft.project.path().join("public").join(COMPONENT_PATH))
        .expect("folder");
    assert!(failure(draft.run()).contains("no component file"));
}

#[test]
fn nothing_runs_once_developer_mode_is_off() {
    let s = setup(&fixtures::echo());
    let draft = Draft::load(&s, Some(BACKEND));
    draft.build(&fixtures::echo());
    let device = s.ctx.device;
    s.vault
        .write_blocking(move |tx| dev::set_mode(tx, device, false).map_err(Into::into))
        .expect("developer mode");
    assert_eq!(draft.run(), Err(InvocationError::Cancelled));
    assert!(!s.ctx.host.backends_started());
}

#[test]
fn a_foreign_table_asks_as_for_an_installed_backend() {
    let query = json!({ "sql": format!("SELECT title FROM {}", events()) }).to_string();
    let component = fixtures::calls_host("extension_database_query", &query);
    let s = setup_pair(&component);
    let draft = Draft::load(&s, Some(BACKEND));
    draft.build(&component);
    let asked = |ctx: &CallContext| {
        call(ctx, "extension_backend_call", &json!({"operation": "go"}))
            .expect_err("asks")
            .code
            .as_u16()
    };
    assert_eq!(asked(&s.ctx), 1004, "the installed backend");
    assert_eq!(asked(&draft.ctx), 1004, "the development version");
}

#[test]
fn unloading_ends_the_running_call() {
    let s = setup(&fixtures::echo());
    let draft = Draft::load(&s, Some(BACKEND));
    draft.build(&fixtures::forever());
    let long = RunBounds {
        wall_clock: Duration::from_secs(60),
        fuel: u64::MAX / 2,
        ..RunBounds::DEFAULT
    };
    // Threads of their own and waits with a bound: a call that is not ended fails, not hangs.
    let (call_over, call_result) = mpsc::channel();
    let ctx = draft.ctx.clone();
    std::thread::spawn(move || call_over.send(run_call(&ctx, &json!({"operation": "go"}), &long)));
    let start = Instant::now();
    while s.ctx.host.backend_gate.running(draft.id) == 0 {
        assert!(start.elapsed() < Duration::from_secs(20), "did not start");
        std::thread::sleep(Duration::from_millis(5));
    }
    let (unloaded, unload_result) = mpsc::channel();
    let (vault, host) = (s.vault.clone(), Arc::clone(&s.ctx.host));
    let (device, id) = (s.ctx.device, draft.id);
    std::thread::spawn(move || {
        unloaded.send(dev_clear::unload_and_release(&vault, &host, device, id))
    });
    let bound = Duration::from_secs(20);
    unload_result
        .recv_timeout(bound)
        .expect("the unload ends")
        .expect("unload");
    assert_eq!(
        call_result.recv_timeout(bound).expect("the call ends"),
        Err(InvocationError::Cancelled)
    );
}

#[cfg(unix)]
#[test]
fn a_pipe_in_place_of_the_component_is_refused_without_waiting() {
    let folder = tempfile::tempdir().expect("folder");
    let pipe = folder.path().join("backend.wasm");
    let name = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes()).expect("path");
    // SAFETY: `name` is a NUL-terminated path that outlives the call.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0, "mkfifo");
    let (sender, opened) = mpsc::channel();
    std::thread::spawn(move || sender.send(super::open_regular(&pipe).map(drop)));
    let refused = opened
        .recv_timeout(Duration::from_secs(10))
        .expect("the open does not wait for a writer");
    assert!(refused.is_err());
}

#[test]
fn a_development_frame_gets_the_request_of_its_project() {
    let s = setup(&fixtures::echo());
    let block = r#"{"component":"backend/backend.wasm","world":"haex:backend@0.1.0","resources":{"wallClockMs":90000}}"#;
    let draft = Draft::load(&s, Some(block));
    assert_eq!(
        crate::extensions::backend::bounds_of(&draft.ctx).wall_clock,
        Duration::from_secs(90)
    );
}
