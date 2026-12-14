//! Tests of the `platform` and `vectors` suites (spec 111 T024): what the probe checked on every
//! platform, now as checks of the self-test.

use std::sync::Arc;

use super::platform::{all_files, speech_detection, suite as platform_suite, AllFilesAccess};
use super::vectors;
use super::{all, Env};
use crate::selftest::suite::{validate, Outcome, Progress};

async fn run(suite: &crate::selftest::suite::Suite, id: &str) -> Outcome {
    let check = suite
        .checks
        .iter()
        .find(|check| check.id == id)
        .unwrap_or_else(|| panic!("no check {id}"));
    (check.run)(Progress::default()).await
}

#[tokio::test]
async fn the_encrypted_vectors_pass_and_say_how_many_checks_ran() {
    let suite = vectors::suite();
    assert_eq!(suite.id, "vectors");
    let detail = vectors::run().expect("the vectors pass");
    assert!(detail.ends_with("checks passed"), "{detail}");
    assert!(matches!(
        run(&suite, "vectors.encrypted").await,
        Outcome::PassedWithDetail { .. }
    ));
}

#[test]
fn all_files_passes_without_the_permission_and_with_a_working_listing() {
    let without = all_files(Ok(false), || {
        panic!("nothing is listed without the permission")
    });
    assert_eq!(without.as_deref(), Ok("granted: false"));
    let with = all_files(Ok(true), || Ok(7));
    assert_eq!(with.as_deref(), Ok("granted: true; 7 entries"));
    let refused = all_files(Ok(true), || {
        Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
    });
    assert!(refused.is_err());
    assert!(all_files(Err("no plugin".to_owned()), || Ok(0)).is_err());
}

#[tokio::test]
async fn all_files_does_not_apply_where_the_system_has_no_such_permission() {
    let suite = platform_suite(None);
    match run(&suite, "platform.all_files").await {
        Outcome::NotApplicable { reason } => assert!(reason.contains("Android"), "{reason}"),
        other => panic!("expected not applicable, got {other:?}"),
    }
}

#[tokio::test]
async fn all_files_follows_the_access_the_system_reports() {
    let granted: AllFilesAccess = Arc::new(|| Ok(false));
    let suite = platform_suite(Some(granted));
    assert!(matches!(
        run(&suite, "platform.all_files").await,
        Outcome::PassedWithDetail { .. }
    ));

    let broken: AllFilesAccess = Arc::new(|| Err("no plugin".to_owned()));
    let suite = platform_suite(Some(broken));
    match run(&suite, "platform.all_files").await {
        Outcome::Failed { seen, .. } => assert!(seen.contains("no plugin"), "{seen}"),
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[cfg(feature = "voice")]
#[tokio::test]
async fn speech_detection_finds_the_sample() {
    assert!(speech_detection(&Progress::default()).is_ok());
    let suite = platform_suite(None);
    assert!(matches!(
        run(&suite, "platform.speech_detection").await,
        Outcome::PassedWithDetail { .. }
    ));
}

#[cfg(not(feature = "voice"))]
#[tokio::test]
async fn speech_detection_does_not_apply_to_a_build_without_voice() {
    assert!(speech_detection(&Progress::default()).is_err());
    let suite = platform_suite(None);
    assert!(matches!(
        run(&suite, "platform.speech_detection").await,
        Outcome::NotApplicable { .. }
    ));
}

#[test]
fn the_suites_of_the_app_have_unique_ids_and_valid_dependencies() {
    let suites = all(&Env::default());
    validate(&suites).expect("the registry is usable");
    let ids: Vec<&str> = suites.iter().map(|suite| suite.id).collect();
    assert!(
        ids.contains(&"platform") && ids.contains(&"vectors"),
        "{ids:?}"
    );
}
