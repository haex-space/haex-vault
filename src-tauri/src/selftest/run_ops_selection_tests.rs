//! What a start may choose (spec 111 T046): the suites of the app by their id, the suites of an
//! extension by the id of the extension and the id of the suite, so a suite of an extension never
//! takes the place of an app suite of the same name.

use std::sync::Arc;

use async_trait::async_trait;
use uuid::Uuid;

use super::run_ops::{
    ext_suite_id, extension_plans, extension_suite_infos, select_all, EXTENSION_SUITE_DEADLINE,
};
use super::runner_tests::{check, passes, suite};
use super::suite::Suite;
use super::test_support::test_extension;
use crate::extensions::agent_tools::slot::McpLink;
use crate::extensions::agent_tools::tool::Links;
use crate::extensions::bridge::frames::FrameSession;
use crate::passwords::test_support::open_test_vault;
use crate::vault_gate::VaultGate;

fn app_suites() -> Vec<Suite> {
    vec![
        suite("files", vec![check("files.a", &[], passes)]),
        suite("media", vec![check("media.a", &[], passes)]),
    ]
}

fn ids(chosen: &[&str]) -> Vec<String> {
    chosen.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn the_app_suites_and_the_suites_of_an_extension_are_told_apart() {
    let ext = test_extension("selftest_run");
    let choice = ids(&["media", &ext_suite_id(ext.id, "files")]);

    let chosen = select_all(app_suites(), std::slice::from_ref(&ext), &choice).expect("chosen");

    assert_eq!(
        chosen.suites.iter().map(|s| s.id).collect::<Vec<_>>(),
        ["media"]
    );
    assert_eq!(chosen.extensions.len(), 1);
    assert_eq!(chosen.extensions[0].extension.id, ext.id);
    assert_eq!(chosen.extensions[0].suites, ["files"]);
}

#[test]
fn a_suite_of_an_extension_named_like_an_app_suite_is_not_that_suite() {
    let ext = test_extension("selftest_run");
    let choice = ids(&[&ext_suite_id(ext.id, "files")]);

    let chosen = select_all(app_suites(), std::slice::from_ref(&ext), &choice).expect("chosen");

    assert!(chosen.suites.is_empty(), "the app's `files` was not chosen");
}

#[test]
fn only_extension_suites_are_a_valid_choice() {
    let ext = test_extension("selftest_run");
    let choice = ids(&[&ext_suite_id(ext.id, "media")]);

    let chosen = select_all(app_suites(), std::slice::from_ref(&ext), &choice).expect("chosen");

    assert!(chosen.suites.is_empty());
    assert_eq!(chosen.extensions[0].suites, ["media"]);
}

#[test]
fn the_suites_of_an_extension_keep_the_order_of_its_manifest() {
    let ext = test_extension("selftest_run");
    let choice = ids(&[
        &ext_suite_id(ext.id, "media"),
        &ext_suite_id(ext.id, "files"),
    ]);

    let chosen = select_all(app_suites(), std::slice::from_ref(&ext), &choice).expect("chosen");

    assert_eq!(chosen.extensions[0].suites, ["files", "media"]);
}

#[test]
fn an_unknown_suite_an_unknown_extension_or_an_empty_choice_is_refused() {
    let ext = test_extension("selftest_run");
    let found = std::slice::from_ref(&ext);
    let other = test_extension("selftest_run");

    for bad in [
        ids(&[&ext_suite_id(ext.id, "nope")]),
        ids(&[&ext_suite_id(other.id, "files")]),
        ids(&["no-uuid/files"]),
        ids(&["nope"]),
        ids(&[]),
    ] {
        assert!(select_all(app_suites(), found, &bad).is_err(), "{bad:?}");
    }
}

struct NoFrame;

#[async_trait]
impl Links for NoFrame {
    async fn open(&self, _: Uuid) -> Result<(Arc<FrameSession>, Arc<McpLink>), String> {
        Err("no frame".to_owned())
    }
}

#[test]
fn the_plan_of_a_chosen_extension_names_it_by_id_and_title_and_gives_each_suite_a_deadline() {
    let (_dir, db) = open_test_vault();
    let db = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let ext = test_extension("selftest_run");
    let choice = ids(&[&ext_suite_id(ext.id, "files")]);
    let chosen = select_all(app_suites(), std::slice::from_ref(&ext), &choice).expect("chosen");
    let links: Arc<dyn Links> = Arc::new(NoFrame);

    let plans = extension_plans(&db, &links, &Default::default(), chosen.extensions);

    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].extension.id, ext.id.to_string());
    assert_eq!(plans[0].extension.name, "Self-test");
    assert_eq!(plans[0].suites, ["files"]);
    assert_eq!(plans[0].deadline, EXTENSION_SUITE_DEADLINE);
}

#[test]
fn the_suites_of_an_extension_are_listed_under_the_ids_a_start_takes() {
    let ext = test_extension("selftest_run");

    let infos = extension_suite_infos(std::slice::from_ref(&ext));

    let listed: Vec<String> = infos.iter().map(|info| info.id.clone()).collect();
    assert_eq!(listed.len(), ext.suites.len());
    assert!(infos.iter().all(|info| info.label.is_some()));
    let chosen = select_all(app_suites(), std::slice::from_ref(&ext), &listed).expect("chosen");
    assert_eq!(chosen.extensions[0].suites.len(), ext.suites.len());
}
