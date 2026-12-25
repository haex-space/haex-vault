//! How an update installs next to the version in use, what a failure leaves behind and how a busy or unstartable program is handled.

use super::*;

#[tokio::test]
async fn an_update_installs_next_to_the_version_in_use_and_leaves_it_untouched() {
    let fixture = Fixture::new();
    let first = put_version(&fixture, "1.0.0").await;
    let before = fs::read(&first.executable).unwrap();

    let updated = put_version(&fixture, "1.1.0").await;

    assert_eq!(fixture.entries("claude"), ["1.0.0", "1.1.0"]);
    assert_eq!(fs::read(&first.executable).unwrap(), before);
    assert!(!updated.confirmed, "the new version has not run yet");
    let record = InstallMarker::read(&fixture.vendor_dir("claude").join("1.0.0")).unwrap();
    assert_eq!(record.version, "1.0.0");
}

#[tokio::test]
async fn the_series_of_an_update_leaves_one_folder_after_a_failure_two_after_a_good_update_and_one_after_the_first_run(
) {
    let fixture = Fixture::new();
    put_version(&fixture, "1.0.0").await;
    lease_of(&fixture, "1.0.0").confirm().unwrap();
    assert_eq!(fixture.entries("claude"), ["1.0.0"]);

    // An update whose program fails its start check: one folder, and no staging folder.
    let bad = script("exit 1");
    let (_server, url) = serve(bad.clone()).await;
    let mut ctx = fixture.context("claude", artifact(&url, &bad, ArtifactKind::File, None));
    ctx.version = "1.1.0".into();
    assert!(matches!(
        run(&ctx).await.unwrap_err(),
        InstallError::SmokeFailed { .. }
    ));
    assert_eq!(fixture.entries("claude"), ["1.0.0"]);

    // The same update with a program that works: two folders until the first run ends.
    put_version(&fixture, "1.1.0").await;
    assert_eq!(fixture.entries("claude"), ["1.0.0", "1.1.0"]);

    // The first normally ended run with the new version: one folder.
    lease_of(&fixture, "1.1.0").confirm().unwrap();
    assert_eq!(fixture.entries("claude"), ["1.1.0"]);

    // Another update, and a run still uses the version it replaces when the new one is
    // confirmed: the old folder waits for that run, then goes.
    put_version(&fixture, "1.2.0").await;
    let old_run = lease_of(&fixture, "1.1.0");
    lease_of(&fixture, "1.2.0").confirm().unwrap();
    assert_eq!(fixture.entries("claude"), ["1.1.0", "1.2.0"]);
    drop(old_run);
    assert_eq!(fixture.entries("claude"), ["1.2.0"]);
}

#[tokio::test]
async fn an_update_whose_download_fails_leaves_the_version_in_use_and_no_staging_folder() {
    let fixture = Fixture::new();
    let first = put_version(&fixture, "1.0.0").await;
    let body = reports("1.1.0");
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/tool"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let mut ctx = fixture.context(
        "claude",
        artifact(
            &format!("{}/tool", server.uri()),
            &body,
            ArtifactKind::File,
            None,
        ),
    );
    ctx.version = "1.1.0".into();

    assert!(matches!(
        run(&ctx).await.unwrap_err(),
        InstallError::ServerError { .. }
    ));

    assert_eq!(fixture.entries("claude"), ["1.0.0"]);
    assert!(first.executable.is_file());
}

#[tokio::test]
#[cfg(unix)]
async fn a_program_that_is_busy_for_a_moment_is_started_after_it() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("tool");
    // While this handle is open for writing, the kernel refuses to execute the file, as it does
    // when a forking thread has inherited the handle of a program an install has just written.
    let writer = fs::File::create(&program).unwrap();
    fs::write(&program, reports("1.0.0")).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let busy = std::process::Command::new(&program).spawn().unwrap_err();
    assert_eq!(
        busy.kind(),
        std::io::ErrorKind::ExecutableFileBusy,
        "the setup must make the program busy"
    );
    let mut command = tokio::process::Command::new(&program);
    let mut writer = Some(writer);
    let mut release_after_busy = || {
        drop(writer.take());
        std::future::ready(())
    };
    let mut child = super::super::spawn_retrying_busy(&mut command, &mut release_after_busy)
        .await
        .expect("started once the program is free");
    assert!(child.wait().await.unwrap().success());
}

#[tokio::test]
async fn a_program_that_cannot_be_started_fails_at_once_and_the_record_says_why() {
    let fixture = Fixture::new();
    // The interpreter does not exist, so the program can never start.
    let body = b"#!/no/such/interpreter\necho \"tool 1.0.0\"\n".to_vec();
    let (_server, url) = serve(body.clone()).await;
    let ctx = fixture.context("claude", artifact(&url, &body, ArtifactKind::File, None));

    let error = run(&ctx).await.unwrap_err();

    assert!(matches!(
        error,
        InstallError::SmokeFailed {
            reason: "start_failed"
        }
    ));
    let record = fs::read_to_string(
        fixture
            .dir
            .path()
            .join("home")
            .join("records")
            .join("tools.log"),
    )
    .unwrap();
    assert!(record.contains("start_check_failed"), "{record}");
    assert!(record.contains("kind=NotFound"), "{record}");
    assert!(!record.contains('/'), "{record}");
}

#[tokio::test]
async fn an_install_whose_choice_cannot_be_kept_leaves_no_version_behind() {
    let fixture = Fixture::new();
    put_version(&fixture, "1.1.0").await;
    fs::create_dir(fixture.vendor_dir("claude").join("selected")).unwrap();
    let program = script("exit 0");
    let (_server, url) = serve(program.clone()).await;
    let mut ctx = fixture.context("claude", artifact(&url, &program, ArtifactKind::File, None));
    ctx.version = "1.0.0".into();

    let error = run(&ctx).await.unwrap_err();

    assert!(matches!(error, InstallError::Io { .. }), "{error:?}");
    assert!(!fixture.vendor_dir("claude").join("1.0.0").exists());
    assert!(fixture.vendor_dir("claude").join("1.1.0").is_dir());
}
