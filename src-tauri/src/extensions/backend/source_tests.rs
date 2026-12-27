//! Loading the component of a stored bundle (spec 110, FR-004, SC-007).

// The test changes a stored blob directly, as damage on disk would.
#![allow(clippy::disallowed_methods)]

use super::*;
use crate::extensions::backend::fixtures;
use crate::extensions::backend::test_support::{setup, setup_without_backend, COMPONENT_PATH};
use crate::extensions::registry::remove::set_enabled;

#[test]
fn a_stored_bundle_with_a_component_loads() {
    let s = setup(&fixtures::echo());
    let prepared = load(&s.ctx, &RunBounds::DEFAULT).expect("loads");
    assert_eq!(
        prepared.hash,
        crate::extensions::backend::runtime::BackendRuntime::hash_of(&fixtures::echo())
    );
}

#[test]
fn a_bundle_without_a_backend_block_has_no_backend() {
    let s = setup_without_backend();
    assert_eq!(
        load(&s.ctx, &RunBounds::DEFAULT).err(),
        Some(InvocationError::NoBackend)
    );
    assert!(!s.ctx.host.backends_started(), "nothing was started for it");
}

#[test]
fn a_development_frame_never_runs_the_component_of_an_installed_bundle() {
    let s = setup(&fixtures::echo());
    let mut dev = s.ctx.clone();
    dev.session = s.ctx.host.frames.open_dev(s.extension, "tab-dev", None);
    assert_eq!(
        load(&dev, &RunBounds::DEFAULT).err(),
        Some(InvocationError::Cancelled)
    );
}

#[test]
fn a_disabled_extension_does_not_load_even_for_the_bundle_it_runs() {
    // A disable does not change the effective bundle: the frame is still the current one, and
    // only the enabled flag tells a call that waited through the disable not to run.
    let s = setup(&fixtures::echo());
    set_enabled(&s.vault, s.extension, false, 10).expect("disable");
    assert_eq!(
        load(&s.ctx, &RunBounds::DEFAULT).err(),
        Some(InvocationError::Cancelled)
    );
    assert_eq!(s.ctx.host.backends().compiled_count(), 0);
}

#[test]
fn a_blob_changed_after_install_is_not_run() {
    let s = setup(&fixtures::echo());
    let bundle_id = s.bundle_id.to_string();
    s.db.write(move |tx| {
        tx.execute(
            "UPDATE extension_blobs SET data = ?1 \
             WHERE hash = (SELECT sha256 FROM extension_bundle_files WHERE bundle_id = ?2 AND path = ?3)",
            &[&vec![0u8; 8], &bundle_id, &COMPONENT_PATH],
        )?;
        Ok(())
    })
    .expect("tamper");
    assert_eq!(
        load(&s.ctx, &RunBounds::DEFAULT).err(),
        Some(InvocationError::Unverified)
    );
    assert_eq!(
        s.ctx.host.backends().compiled_count(),
        0,
        "nothing was compiled"
    );
}

/// Changes the stored component as damage on disk would.
fn tamper(s: &crate::extensions::backend::test_support::Setup) {
    let bundle_id = s.bundle_id.to_string();
    s.db.write(move |tx| {
        tx.execute(
            "UPDATE extension_blobs SET data = ?1 \
             WHERE hash = (SELECT sha256 FROM extension_bundle_files WHERE bundle_id = ?2 AND path = ?3)",
            &[&vec![0u8; 8], &bundle_id, &COMPONENT_PATH],
        )?;
        Ok(())
    })
    .expect("tamper");
}

#[test]
fn a_repeat_call_runs_the_code_that_was_verified_when_it_was_compiled() {
    let s = setup(&fixtures::echo());
    let first = load(&s.ctx, &RunBounds::DEFAULT).expect("loads");
    tamper(&s);
    let second =
        load(&s.ctx, &RunBounds::DEFAULT).expect("the verified code is still the one that runs");
    assert!(Arc::ptr_eq(&first, &second), "the same compiled component");
    assert_eq!(s.ctx.host.backends().compiled_count(), 1);
}

#[test]
fn a_blob_changed_while_the_process_runs_is_refused_when_the_component_is_made_again() {
    let s = setup(&fixtures::echo());
    load(&s.ctx, &RunBounds::DEFAULT).expect("loads");
    tamper(&s);
    // What a process start, an update or a disable does to the compiled entries.
    s.ctx.host.backends().forget_extension(s.extension);
    assert_eq!(
        load(&s.ctx, &RunBounds::DEFAULT).err(),
        Some(InvocationError::Unverified)
    );
}

#[test]
fn a_cached_component_over_the_bound_is_not_served() {
    let s = setup(&fixtures::echo());
    load(&s.ctx, &RunBounds::DEFAULT).expect("loads");
    let tight = RunBounds {
        max_component: fixtures::echo().len() - 1,
        ..RunBounds::DEFAULT
    };
    assert_eq!(
        load(&s.ctx, &tight).err(),
        Some(InvocationError::Unverified)
    );
}

#[test]
fn a_component_over_the_bound_is_not_loaded() {
    let s = setup(&fixtures::echo());
    let bounds = RunBounds {
        max_component: 16,
        ..RunBounds::DEFAULT
    };
    assert_eq!(
        load(&s.ctx, &bounds).err(),
        Some(InvocationError::Unverified)
    );
}

#[test]
fn the_second_load_does_not_compile_again() {
    let s = setup(&fixtures::echo());
    let first = load(&s.ctx, &RunBounds::DEFAULT).expect("first");
    let second = load(&s.ctx, &RunBounds::DEFAULT).expect("second");
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(s.ctx.host.backends().compiled_count(), 1);
}

fn verdict(s: &crate::extensions::backend::test_support::Setup) -> String {
    let id = s.bundle_id;
    let state = s
        .vault
        .read_blocking(move |q| {
            crate::extensions::bundle::store::verify_stored_bundle(q, id).map_err(Into::into)
        })
        .expect("read");
    match state {
        crate::extensions::bundle::store::StoredBundleState::Ready(_) => "ready",
        crate::extensions::bundle::store::StoredBundleState::Transferring => "transferring",
        crate::extensions::bundle::store::StoredBundleState::SignatureFailed(_) => {
            "signature_failed"
        }
    }
    .to_owned()
}

#[test]
fn a_changed_byte_of_the_component_fails_the_start_check_and_the_load() {
    let s = setup(&fixtures::echo());
    assert_eq!(verdict(&s), "ready");
    let bundle_id = s.bundle_id.to_string();
    s.db.write(move |tx| {
        tx.execute(
            "UPDATE extension_blobs SET data = ?1 \
             WHERE hash = (SELECT sha256 FROM extension_bundle_files WHERE bundle_id = ?2 AND path = ?3)",
            &[&fixtures::returns_text("\"changed\""), &bundle_id, &COMPONENT_PATH],
        )?;
        Ok(())
    })
    .expect("tamper");
    assert_eq!(verdict(&s), "signature_failed");
    assert_eq!(
        load(&s.ctx, &RunBounds::DEFAULT).err(),
        Some(InvocationError::Unverified)
    );
}

#[test]
fn a_swapped_file_fails_the_start_check_and_is_not_run_as_the_component() {
    let s = setup(&fixtures::echo());
    let bundle_id = s.bundle_id.to_string();
    // The component's row now names the blob of the entry page: consistent for the table check,
    // but not what the signature lists.
    s.db.write(move |tx| {
        tx.execute(
            "UPDATE extension_bundle_files SET sha256 = \
             (SELECT sha256 FROM extension_bundle_files WHERE bundle_id = ?1 AND path = 'index.html') \
             WHERE bundle_id = ?1 AND path = ?2",
            &[&bundle_id, &COMPONENT_PATH],
        )?;
        Ok(())
    })
    .expect("swap");
    assert_eq!(verdict(&s), "signature_failed");
    let loaded = load(&s.ctx, &RunBounds::DEFAULT);
    assert!(
        loaded.is_err(),
        "an entry page is not a component, so nothing runs"
    );
}
