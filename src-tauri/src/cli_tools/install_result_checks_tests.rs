//! The start check, refused packages, damaged folders and that nothing written names a path or the vault.

use super::*;

#[tokio::test]
async fn a_program_that_fails_its_start_check_is_discarded_and_the_previous_version_stays() {
    let fixture = Fixture::new();
    let first = reports("0.9.0");
    let (_server, url) = serve(first.clone()).await;
    let mut older = fixture.context("claude", artifact(&url, &first, ArtifactKind::File, None));
    older.version = "0.9.0".into();
    let kept = run(&older).await.unwrap();

    for (body, reason) in [
        (script("exit 1"), "exit_status"),
        (reports("9.9.9"), "version_mismatch"),
        (reports("1.0.0-extra"), "version_mismatch"),
    ] {
        let (_server, url) = serve(body.clone()).await;
        let ctx = fixture.context("claude", artifact(&url, &body, ArtifactKind::File, None));
        let error = run(&ctx).await.unwrap_err();
        assert_eq!(error, InstallError::SmokeFailed { reason }, "{reason}");
        assert_eq!(error.code(), "cli_tools.smoke_failed");
        assert_eq!(
            fixture.entries("claude"),
            ["0.9.0"],
            "{reason}: nothing published"
        );
        assert!(
            kept.executable.is_file(),
            "the previous version is untouched"
        );
    }
}

#[tokio::test]
async fn a_program_that_cannot_start_fails_the_start_check() {
    let fixture = Fixture::new();
    let body = b"this is not a program".to_vec();
    let (_server, url) = serve(body.clone()).await;
    let ctx = fixture.context("claude", artifact(&url, &body, ArtifactKind::File, None));
    let error = run(&ctx).await.unwrap_err();
    assert_eq!(
        error,
        InstallError::SmokeFailed {
            reason: "start_failed"
        }
    );
    assert!(fixture.entries("claude").is_empty());
}

#[tokio::test]
async fn a_package_with_a_link_in_it_is_refused() {
    let fixture = Fixture::new();
    let archive = tar_gz(|b| {
        add(b, "bin/codex", 0o755, &reports(VERSION));
        let mut header = Header::new_gnu();
        header.set_entry_type(EntryType::Symlink);
        header.set_size(0);
        header.set_cksum();
        b.append_link(&mut header, "bin/evil", "/etc/passwd")
            .unwrap();
    });
    let (_server, url) = serve(archive.clone()).await;
    let ctx = fixture.context(
        "codex",
        artifact(&url, &archive, ArtifactKind::TarGz, Some(1000)),
    );

    let error = run(&ctx).await.unwrap_err();

    assert!(
        matches!(error, InstallError::UnpackRefused { .. }),
        "{error:?}"
    );
    assert!(fixture.entries("codex").is_empty());
}

#[tokio::test]
async fn a_package_without_its_program_is_refused() {
    let fixture = Fixture::new();
    let archive = tar_gz(|b| add(b, "readme.txt", 0o644, b"hello"));
    let (_server, url) = serve(archive.clone()).await;
    let ctx = fixture.context(
        "codex",
        artifact(&url, &archive, ArtifactKind::TarGz, Some(5)),
    );
    let error = run(&ctx).await.unwrap_err();
    assert!(
        matches!(error, InstallError::UnpackRefused { .. }),
        "{error:?}"
    );
    assert!(fixture.entries("codex").is_empty());
}

#[tokio::test]
async fn a_damaged_folder_of_the_same_version_is_replaced() {
    let fixture = Fixture::new();
    let body = reports(VERSION);
    let (_server, url) = serve(body.clone()).await;
    let ctx = fixture.context("claude", artifact(&url, &body, ArtifactKind::File, None));
    let broken = ctx.vendor_dir.join(VERSION);
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("claude"), "half a program").unwrap();

    let installation = run(&ctx).await.unwrap();

    assert_eq!(fs::read(installation.executable).unwrap(), body);
    assert_eq!(
        fixture.entries("claude"),
        [VERSION],
        "the damaged folder is gone"
    );
}

#[tokio::test]
async fn nothing_that_is_written_names_a_path_or_the_vault() {
    let fixture = Fixture::new();
    let body = reports("5.5.5");
    let (_server, url) = serve(body.clone()).await;
    let ctx = fixture.context("claude", artifact(&url, &body, ArtifactKind::File, None));
    let error = run(&ctx).await.unwrap_err();
    let text = error.to_string();
    let home = fixture.dir.path().to_string_lossy().into_owned();
    assert!(!text.contains(&home), "{text}");
    let record = fs::read_to_string(
        fixture
            .dir
            .path()
            .join("home")
            .join("records")
            .join("tools.log"),
    )
    .unwrap();
    assert!(record.contains("install_started"));
    assert!(record.contains("install_failed"));
    assert!(record.contains("code=smoke_failed"));
    assert!(!record.contains(&home) && !record.contains('/'), "{record}");
}
