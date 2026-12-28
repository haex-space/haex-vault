use super::*;
use crate::extensions::backend::fixtures;
use crate::extensions::backend::test_support::{bundle, bundle_versioned, BACKED, BACKEND};
use crate::extensions::registry::backend_limits;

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

fn requesting(version: &str, resources: &str) -> Vec<u8> {
    let resources = if resources.is_empty() {
        String::new()
    } else {
        format!(r#","resources":{resources}"#)
    };
    let block = format!(
        r#"{{"component":"backend/backend.wasm","world":"haex:backend@0.1.0"{resources}}}"#
    );
    bundle_versioned(
        BACKED,
        "backed",
        version,
        "{}",
        Some((&block, &fixtures::echo())),
        None,
    )
}

fn confirmed_of(v: &Vault, extension: Uuid) -> (Option<u64>, Option<u64>) {
    let request = v
        .vault
        .read_blocking(move |q| {
            backend_limits::confirmed(q, extension).map_err(haex_crdt::Error::from)
        })
        .unwrap();
    (request.wall_clock_ms, request.memory_mib)
}

#[test]
fn a_first_install_shows_the_request_and_stores_it_as_confirmed() {
    let v = vault();
    let bytes = requesting("1.0.0", r#"{"wallClockMs":120000,"memoryMiB":1048576}"#);
    let view = v.preview(&bytes).backend.expect("a request");
    assert_eq!(view.wall_clock_ms, Some(120_000));
    assert_eq!(view.effective.wall_clock_ms, 120_000);
    assert!(view.above_default);
    assert!(view.throttled);
    assert!(!view.raises);
    let installed = v.install(&bytes, vec![], false).unwrap();
    assert_eq!(
        confirmed_of(&v, installed.ids.extension_id),
        (Some(120_000), Some(1_048_576))
    );
}

#[test]
fn an_update_that_raises_a_value_needs_the_confirmation() {
    let v = vault();
    let first = requesting("1.0.0", r#"{"wallClockMs":120000}"#);
    let id = v.install(&first, vec![], false).unwrap().ids.extension_id;
    for resources in [r#"{"wallClockMs":120001}"#, r#"{"memoryMiB":65}"#] {
        let update = requesting("1.1.0", resources);
        assert!(v.preview(&update).backend.expect("a request").raises);
        assert!(matches!(
            v.install(&update, vec![], false),
            Err(HaexError::ExtensionInstall { reason })
                if reason == "backend_resources_not_confirmed"
        ));
        assert_eq!(confirmed_of(&v, id), (Some(120_000), None));
    }
    let update = requesting("1.1.0", r#"{"wallClockMs":180000}"#);
    v.install(&update, vec![], true).unwrap();
    assert_eq!(confirmed_of(&v, id), (Some(180_000), None));
}

#[test]
fn a_confirmed_value_below_the_default_is_what_an_update_is_compared_with() {
    let v = vault();
    let first = requesting("1.0.0", r#"{"wallClockMs":5000}"#);
    let id = v.install(&first, vec![], false).unwrap().ids.extension_id;
    let update = requesting("1.1.0", r#"{"wallClockMs":30000}"#);
    assert!(v.preview(&update).backend.expect("a request").raises);
    assert!(v.install(&update, vec![], false).is_err());
    assert_eq!(confirmed_of(&v, id), (Some(5_000), None));
}

#[test]
fn an_update_that_asks_no_more_passes_and_one_without_a_request_drops_it() {
    let v = vault();
    let first = requesting("1.0.0", r#"{"wallClockMs":120000,"memoryMiB":128}"#);
    let id = v.install(&first, vec![], false).unwrap().ids.extension_id;
    let less = requesting("1.1.0", r#"{"wallClockMs":30000,"memoryMiB":128}"#);
    assert!(!v.preview(&less).backend.expect("a request").raises);
    v.install(&less, vec![], false).unwrap();
    assert_eq!(confirmed_of(&v, id), (Some(30_000), Some(128)));

    let without = requesting("1.2.0", "");
    assert!(v.preview(&without).backend.is_none());
    v.install(&without, vec![], false).unwrap();
    assert_eq!(confirmed_of(&v, id), (None, None));

    let up_to_the_defaults = requesting("1.3.0", r#"{"wallClockMs":60000,"memoryMiB":64}"#);
    assert!(
        !v.preview(&up_to_the_defaults)
            .backend
            .expect("a request")
            .raises
    );
    v.install(&up_to_the_defaults, vec![], false).unwrap();
}
