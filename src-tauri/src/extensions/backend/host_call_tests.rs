//! What a backend may ask the host (spec 110, FR-005 to FR-008, FR-024, SC-003): the corpus of
//! bypass attempts. Every case that a frame's call decides is run through the frame's dispatch
//! and through the backend's `host.call` of the same session, and both must give the same
//! answer; what a backend is not offered at all answers "not supported".

use serde_json::{json, Value};

use super::caller::HostBridge;
use super::host_call::SessionBridge;
use super::limits::RunBounds;
use super::test_support::{calendar_tables, events, setup, setup_pair, Setup};
use crate::extensions::backend::fixtures;
use crate::extensions::bridge::dispatch::{all_methods, call};

/// The answer of the frame's own call, as `(code, ok)`.
fn by_frame(s: &Setup, method: &str, params: &Value) -> Result<Value, u16> {
    call(&s.ctx, method, params).map_err(|error| error.code.as_u16())
}

/// The answer a component gets from `host.call`, as `(code, ok)`.
fn by_backend(s: &Setup, method: &str, params: &Value) -> Result<Value, u16> {
    let mut bridge = SessionBridge::new(
        &s.ctx,
        std::sync::Arc::new(super::clock::InvocationClock::new(
            std::time::Instant::now() + std::time::Duration::from_secs(10),
        )),
    );
    match bridge.call(method, &params.to_string()) {
        Ok(text) => Ok(serde_json::from_str(&text).expect("a result is JSON")),
        Err(text) => {
            let error: Value = serde_json::from_str(&text).expect("an error is JSON");
            Err(error["code"].as_u64().expect("a code") as u16)
        }
    }
}

/// A request that every method refuses before it acts: no parameter is valid. A method that has
/// no required parameter answers with its own result or a permission answer; either way the
/// frame and the backend must agree.
fn empty() -> Value {
    json!({})
}

#[test]
fn a_method_the_old_list_withheld_answers_as_it_does_for_the_frame() {
    let s = setup(&fixtures::echo());
    for method in [
        "extension_filesystem_read_file",
        "extension_filesystem_read_dir",
        "extension_mail_list_mailboxes",
        "extension_header_set",
        "extension_dialog_confirm",
    ] {
        let frame = by_frame(&s, method, &empty());
        assert_ne!(frame, Err(8000), "{method} is a frame method");
        assert_eq!(by_backend(&s, method, &empty()), frame, "{method}");
    }
}

#[test]
fn an_invented_name_answers_not_supported_on_both_paths() {
    let s = setup(&fixtures::echo());
    assert_eq!(by_frame(&s, "extension_not_a_method", &empty()), Err(8000));
    assert_eq!(
        by_backend(&s, "extension_not_a_method", &empty()),
        Err(8000)
    );
}

/// SC-003: every bridge method except `extension_backend_call` gives the backend the answer it
/// gives the frame for the same request (compared by code or result). A method whose outcome is
/// a permission prompt is compared by code, because the question itself is raised after the
/// invocation (research R7).
#[test]
fn every_method_answers_a_backend_as_it_answers_the_frame() {
    let s = setup(&fixtures::echo());
    for method in all_methods() {
        // A backend does not get the calls that start something a frame owns (`NOT_FOR_BACKENDS`).
        if crate::extensions::bridge::backend_methods::NOT_FOR_BACKENDS.contains(&method.name) {
            continue;
        }
        let frame = by_frame(&s, method.name, &empty());
        let backend = by_backend(&s, method.name, &empty());
        assert_ne!(backend, Err(8000), "{} is withheld", method.name);
        assert_eq!(backend, frame, "{}", method.name);
    }
}

#[test]
fn a_read_of_a_core_table_is_refused_as_the_frame_is_refused() {
    let s = setup(&fixtures::echo());
    let params = json!({ "sql": "SELECT * FROM haex_extensions" });
    let frame = by_frame(&s, "extension_database_query", &params);
    assert!(frame.is_err(), "{frame:?}");
    assert_eq!(by_backend(&s, "extension_database_query", &params), frame);
}

#[test]
fn a_foreign_table_asks_without_a_grant_and_answers_the_same_with_one() {
    let s = setup_pair(&fixtures::echo());
    let params = json!({ "sql": format!("SELECT title FROM {}", events()) });

    assert_eq!(by_frame(&s, "extension_database_query", &params), Err(1004));
    assert_eq!(
        by_backend(&s, "extension_database_query", &params),
        Err(1004)
    );

    s.grant("read", &calendar_tables());
    let frame = by_frame(&s, "extension_database_query", &params);
    assert_eq!(
        frame.as_ref().map(|v| v["rows"].clone()),
        Ok(json!([["Standup"]]))
    );
    assert_eq!(by_backend(&s, "extension_database_query", &params), frame);
}

#[test]
fn a_write_to_a_foreign_table_needs_its_own_grant() {
    let s = setup_pair(&fixtures::echo());
    let params =
        json!({ "sql": format!("INSERT INTO {} (id, title) VALUES ('e2', 'x')", events()) });
    s.grant("read", &calendar_tables());
    assert_eq!(
        by_frame(&s, "extension_database_execute", &params),
        Err(1004)
    );
    assert_eq!(
        by_backend(&s, "extension_database_execute", &params),
        Err(1004)
    );
}

#[test]
fn a_parameter_that_names_another_extension_still_reaches_only_the_callers_own_data() {
    let s = setup_pair(&fixtures::echo());
    let calendar = s.calendar.expect("a calendar").to_string();
    // The calendar's frame stores a value; the backend of `backed` names the calendar and asks.
    call(
        &s.ctx_of(s.calendar.expect("a calendar")),
        "extension_web_storage_set_item",
        &json!({"key": "secret", "value": "calendar's"}),
    )
    .expect("the calendar stores");
    let params = json!({"key": "secret", "extensionId": calendar, "extension": calendar});
    assert_eq!(
        by_backend(&s, "extension_web_storage_get_item", &params),
        Ok(Value::Null)
    );
    assert_eq!(
        by_frame(&s, "extension_web_storage_get_item", &params),
        Ok(Value::Null)
    );
}

#[test]
fn a_backend_cannot_start_a_backend_not_even_its_own() {
    let s = setup(&fixtures::echo());
    assert_eq!(
        by_backend(&s, "extension_backend_call", &json!({"operation": "x"})),
        Err(8000)
    );
    assert!(
        !s.ctx.host.backends_started(),
        "no second invocation was started"
    );
}

#[test]
fn a_component_calling_the_frames_backend_method_fails_without_a_second_run() {
    let component = fixtures::calls_host("extension_backend_call", r#"{"operation":"x"}"#);
    let s = setup(&component);
    let outcome = super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT);
    let Err(super::error::InvocationError::BackendFailure(text)) = outcome else {
        panic!("the component returned the host's error: {outcome:?}");
    };
    assert!(text.contains("8000"), "{text}");
    assert_eq!(
        s.ctx.host.backends().compiled_count(),
        1,
        "only the one component was compiled"
    );
}

#[test]
fn a_component_reaches_its_own_storage_through_host_call() {
    let component = fixtures::calls_host("extension_web_storage_get_item", r#"{"key":"nothing"}"#);
    let s = setup(&component);
    let outcome = super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT);
    assert_eq!(outcome, Ok(Value::Null));
}

#[test]
fn a_prompt_raised_by_a_component_reaches_the_user_once_and_the_frame_gets_the_prompt() {
    let params = format!(
        r#"{{"sql":"SELECT title FROM {}"}}"#,
        events().replace('"', "\\\"")
    );
    let component = fixtures::calls_host("extension_database_query", &params);
    let s = setup_pair(&component);
    let outcome = crate::extensions::bridge::dispatch::call(
        &s.ctx,
        "extension_backend_call",
        &json!({"operation": "go"}),
    );
    match outcome {
        Err(error) => {
            assert_eq!(
                error.code.as_u16(),
                1004,
                "the frame receives the prompt after the backend ends"
            );
        }
        other => panic!("the prompt: {other:?}"),
    }
    assert_eq!(
        s.questions(),
        1,
        "one question, in the name of the extension"
    );
}

#[test]
fn after_the_grant_the_repeat_returns_the_result() {
    let params = format!(
        r#"{{"sql":"SELECT title FROM {}"}}"#,
        events().replace('"', "\\\"")
    );
    let component = fixtures::calls_host("extension_database_query", &params);
    let s = setup_pair(&component);
    let first = super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT);
    assert!(first.is_err());
    s.grant("read", &calendar_tables());
    let second = super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT)
        .expect("the result after the grant");
    assert_eq!(second["rows"], json!([["Standup"]]));
}

#[test]
fn after_a_stored_denial_the_call_ends_with_the_denial() {
    let params = format!(
        r#"{{"sql":"SELECT title FROM {}"}}"#,
        events().replace('"', "\\\"")
    );
    let component = fixtures::calls_host("extension_database_query", &params);
    let s = setup_pair(&component);
    crate::extensions::commands::permissions::set(
        &s.vault,
        s.ctx.device,
        crate::extensions::commands::permissions::PermissionSetArgs {
            extension_id: s.extension.to_string(),
            kind: "database".into(),
            action: "read".into(),
            target: calendar_tables(),
            status: "denied".into(),
            replaces: None,
        },
        4,
    )
    .expect("deny");
    match super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT) {
        Err(super::error::InvocationError::Permission(error)) => {
            assert_eq!(error.code.as_u16(), 1002);
        }
        other => panic!("the denial: {other:?}"),
    }
}

// Parity with a grant (acceptance 2.1a, 2.3): what the extension's own grants allow, the backend
// may do, and what they do not allow asks as it asks the frame.

/// A folder with one file, made before the component so its path can be put into the component.
fn a_file() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("a temp folder");
    let base = std::fs::canonicalize(dir.path()).expect("canonical");
    let folder = base.join("granted");
    std::fs::create_dir_all(&folder).expect("folder");
    let file = folder.join("note.txt");
    std::fs::write(&file, "inside").expect("file");
    (dir, folder, file)
}

/// A file-system environment on the setup's host that reaches below `base`.
fn reach(s: &Setup, base: &std::path::Path) {
    use crate::extensions::fs::test_support::FakeDialogs;
    use crate::extensions::fs::FsEnvironment;
    use crate::files::test_support::PathOpener;

    s.ctx.host.fs.set_environment(FsEnvironment {
        denied: crate::files::local::OwnPlaces::new(vec![base.join("haex-data")]),
        known: vec![("home", base.to_path_buf())],
        dialogs: std::sync::Arc::new(FakeDialogs::default()),
        scratch: base.join("scratch"),
        free_paths: true,
        opener: std::sync::Arc::new(PathOpener {
            roots: None,
            documents: None,
        }),
    });
}

/// The extension may read below `folder`.
fn grant_files(s: &Setup, folder: &std::path::Path) {
    use crate::extensions::permissions::store::{self, NewPermission};
    use crate::extensions::permissions::VAULT_WIDE;

    let (id, target) = (s.extension, folder.to_string_lossy().into_owned());
    s.vault
        .write_blocking(move |tx| {
            store::put(
                tx,
                id,
                &NewPermission {
                    kind: "filesystem",
                    action: "read",
                    target: &target,
                    status: "granted",
                    declared: false,
                    vault_device_uuid: VAULT_WIDE,
                },
                1,
            )
            .map(drop)
            .map_err(Into::into)
        })
        .expect("grant");
}

fn read_params(file: &std::path::Path) -> String {
    json!({ "path": file.to_string_lossy() }).to_string()
}

#[test]
fn a_component_reads_a_file_its_extension_may_read_and_gets_the_frames_bytes() {
    let (dir, folder, file) = a_file();
    let component = fixtures::calls_host("extension_filesystem_read_file", &read_params(&file));
    let s = setup(&component);
    reach(&s, dir.path());
    grant_files(&s, &folder);
    let frame = by_frame(
        &s,
        "extension_filesystem_read_file",
        &serde_json::from_str(&read_params(&file)).expect("json"),
    )
    .expect("the frame reads");
    assert_eq!(frame, json!("aW5zaWRl"));
    let outcome = super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT);
    assert_eq!(outcome, Ok(frame));
}

#[test]
fn without_the_grant_a_component_ends_with_the_frames_1004_and_the_question_is_open() {
    let (dir, _folder, file) = a_file();
    let component = fixtures::calls_host("extension_filesystem_read_file", &read_params(&file));
    let s = setup(&component);
    reach(&s, dir.path());
    // The backend's call comes first, so the one open question is the one it caused.
    let outcome = crate::extensions::bridge::dispatch::call(
        &s.ctx,
        "extension_backend_call",
        &json!({"operation": "go"}),
    );
    match outcome {
        Err(error) => assert_eq!(error.code.as_u16(), 1004, "the frame gets the prompt"),
        other => panic!("the prompt: {other:?}"),
    }
    assert_eq!(s.questions(), 1, "one question is open for the user");
    let frame = by_frame(
        &s,
        "extension_filesystem_read_file",
        &serde_json::from_str(&read_params(&file)).expect("json"),
    );
    assert_eq!(
        frame,
        Err(1004),
        "the frame's own call gets the same answer"
    );
}

#[test]
fn a_component_that_fetches_an_address_without_a_grant_gets_the_frames_1004() {
    let params = r#"{"url":"https://no-grant.example.invalid/"}"#;
    let component = fixtures::calls_host("extension_web_fetch", params);
    let s = setup(&component);
    let frame = by_frame(
        &s,
        "extension_web_fetch",
        &serde_json::from_str(params).expect("json"),
    );
    assert_eq!(frame, Err(1004));
    match super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT) {
        Err(super::error::InvocationError::Permission(error)) => {
            assert_eq!(error.code.as_u16(), 1004);
        }
        other => panic!("the prompt: {other:?}"),
    }
}
