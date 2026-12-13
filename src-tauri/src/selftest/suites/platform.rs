//! The suite `platform`: what the platform probe of spec 044 checks besides the window's own
//! steps (spec 111 R6). The probe calls the same functions, so there is one implementation of each
//! step.

use std::sync::Arc;
use std::time::Duration;

use crate::selftest::suite::{Check, CheckFuture, Outcome, Progress, Suite};

/// Says whether haex-vault holds "Zugriff auf alle Dateien" (Android), or why that could not be
/// found out.
pub type AllFilesAccess = Arc<dyn Fn() -> Result<bool, String> + Send + Sync>;

/// The all-files step for `granted` (or why it could not be checked): without the permission nothing
/// more is expected; with it `listing` of the shared storage must have worked. `Ok` and `Err` both
/// carry the detail.
pub fn all_files(
    granted: Result<bool, String>,
    listing: impl FnOnce() -> std::io::Result<usize>,
) -> Result<String, String> {
    match granted {
        Ok(false) => Ok("granted: false".to_owned()),
        Ok(true) => match listing() {
            Ok(count) => Ok(format!("granted: true; {count} entries")),
            Err(error) => Err(format!("granted: true; the listing failed: {error}")),
        },
        Err(error) => Err(format!("not checked: {error}")),
    }
}

/// The pause detection finds the speech in `de_sample.wav`.
#[cfg(feature = "voice")]
pub fn speech_detection(progress: &Progress) -> Result<String, String> {
    use crate::assistant::vad::PauseDetector;

    const MODEL: &[u8] = crate::assistant::assets::SILERO_VAD;
    const SAMPLE: &[u8] = include_bytes!("../../stt/fixtures/de_sample.wav");

    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let model = dir.path().join("silero_vad.int8.onnx");
    progress.step("writing the speech model");
    std::fs::write(&model, MODEL).map_err(|error| error.to_string())?;
    progress.step("loading the speech model");
    let mut detector = PauseDetector::new(&model, 800).map_err(|error| error.to_string())?;
    progress.step("processing the speech sample");
    let mut utterances = detector.push(&crate::stt::fixture_wav::decode_fixture_wav(SAMPLE));
    utterances.extend(detector.finish());
    match utterances.len() {
        0 => Err("no speech found in the sample".to_owned()),
        count => Ok(format!("{count} utterances")),
    }
}

/// A build without the voice feature has no speech detection to check.
#[cfg(not(feature = "voice"))]
pub fn speech_detection(_: &Progress) -> Result<String, String> {
    Err("this build has no voice control".to_owned())
}

fn outcome_of(tried: &str, result: Result<String, String>) -> Outcome {
    match result {
        Ok(detail) => Outcome::PassedWithDetail { detail },
        Err(seen) => Outcome::Failed {
            tried: tried.to_owned(),
            seen,
        },
    }
}

fn speech(progress: Progress) -> CheckFuture {
    Box::pin(async move {
        if cfg!(not(feature = "voice")) {
            return Outcome::NotApplicable {
                reason: "this build has no voice control".to_owned(),
            };
        }
        let blocking_progress = progress.clone();
        progress.step("loading the speech model and processing the sample");
        match tokio::task::spawn_blocking(move || speech_detection(&blocking_progress)).await {
            Ok(result) => outcome_of("ran the pause detection on the built-in sample", result),
            Err(error) => Outcome::Failed {
                tried: "ran the pause detection on the built-in sample".to_owned(),
                seen: format!("the check stopped: {error}"),
            },
        }
    })
}

fn all_files_check(access: Option<AllFilesAccess>) -> Check {
    Check {
        id: "platform.all_files",
        name: "Access to all files",
        depends_on: &[],
        deadline: Duration::from_secs(30),
        run: Box::new(move |progress| {
            let access = access.clone();
            Box::pin(async move {
                let Some(access) = access else {
                    return Outcome::NotApplicable {
                        reason: "only Android has a permission for all files".to_owned(),
                    };
                };
                let blocking_progress = progress.clone();
                progress.step("checking the all-files permission");
                let result = tokio::task::spawn_blocking(move || {
                    all_files(access(), || {
                        blocking_progress.step("listing shared storage");
                        Ok(std::fs::read_dir("/storage/emulated/0")?.count())
                    })
                })
                .await
                .unwrap_or_else(|error| Err(format!("the check stopped: {error}")));
                outcome_of(
                    "asked for the permission and listed the shared storage",
                    result,
                )
            })
        }),
    }
}

/// The suite; `access` is `Some` only on Android.
pub fn suite(access: Option<AllFilesAccess>) -> Suite {
    Suite {
        id: "platform",
        checks: vec![
            all_files_check(access),
            Check {
                id: "platform.speech_detection",
                name: "Speech detection",
                depends_on: &[],
                deadline: Duration::from_secs(60),
                run: Box::new(speech),
            },
        ],
    }
}
