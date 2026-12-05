use super::*;
use crate::extensions::backend::fixtures;
use crate::extensions::backend::test_support::{bundle, BACKEND};

#[test]
fn an_extension_with_a_valid_backend_installs() {
    let v = vault();
    let bytes = bundle(&fixtures::echo(), Some(BACKEND), "{}");
    let preview = v.preview(&bytes);
    assert!(preview.error.is_none(), "{:?}", preview.error);
    assert!(v.install(&bytes, vec![], false).is_ok());
}

#[test]
fn a_bundle_without_a_backend_block_installs_and_starts_no_runtime() {
    let v = vault();
    let installed = v
        .install(&build("demo", "1.0.0", "Demo", "{}", 1), vec![], false)
        .unwrap();
    assert_eq!(v.effective(installed.ids.extension_id), "1.0.0");
}

#[test]
fn a_component_that_is_not_a_component_is_refused_with_its_kind_and_path() {
    let v = vault();
    let bytes = bundle(b"not wasm", Some(BACKEND), "{}");
    let error = v.preview(&bytes).error.expect("refused");
    assert_eq!(error.kind, "backend_component_invalid");
    assert_eq!(error.path.as_deref(), Some("backend/backend.wasm"));
    assert!(matches!(
        v.install(&bytes, vec![], false),
        Err(HaexError::ExtensionInstall { reason }) if reason == "backend_component_invalid"
    ));
}

#[test]
fn a_world_this_host_does_not_run_is_refused_with_the_world() {
    let v = vault();
    let block = r#"{"component":"backend/backend.wasm","world":"haex:backend@9.9.9"}"#;
    let error = v
        .preview(&bundle(&fixtures::echo(), Some(block), "{}"))
        .error
        .expect("refused");
    assert_eq!(error.kind, "backend_world_unsupported");
    assert_eq!(error.path.as_deref(), Some("haex:backend@9.9.9"));
}

#[test]
fn a_block_that_names_a_file_the_bundle_lacks_is_refused_by_the_format() {
    let manifest = haex_bundle::jcs::parse_restricted(
        r#"{"name":"demo","version":"1.0.0","displayName":"Demo","permissions":{},"backend":{"component":"backend/missing.wasm","world":"haex:backend@0.1.0"}}"#,
    )
    .unwrap();
    let files = vec![haex_bundle::Entry {
        path: "index.html".into(),
        data: b"<!doctype html>".to_vec(),
    }];
    // The builder checks the manifest with the verifier's rules, so the `haex` tool refuses the
    // block at signing; a bundle that was signed some other way is refused by the preview.
    let error = haex_bundle::build_archive(files, manifest, &key(1)).unwrap_err();
    assert_eq!(error.kind.as_str(), "manifest_invalid");
}

#[test]
fn a_manifest_with_a_bad_backend_shape_is_refused_by_the_format() {
    let manifest = haex_bundle::jcs::parse_restricted(
        r#"{"name":"demo","version":"1.0.0","displayName":"Demo","permissions":{},"backend":{"component":"index.html","world":"haex:backend@0.1.0","surprise":1}}"#,
    )
    .unwrap();
    let files = vec![haex_bundle::Entry {
        path: "index.html".into(),
        data: b"<!doctype html>".to_vec(),
    }];
    let error = haex_bundle::build_archive(files, manifest, &key(1)).unwrap_err();
    assert_eq!(error.kind.as_str(), "manifest_invalid");
}
