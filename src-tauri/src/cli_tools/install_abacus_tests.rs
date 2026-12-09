//! Installing the Abacus release with its signature file on Linux and Windows and discarding a program that reports another version.

use super::*;

#[tokio::test]
async fn an_abacus_release_is_installed_with_its_signature_file_and_the_version_line_of_the_tool() {
    let fixture = Fixture::new();
    let program = abacus_says(VERSION);
    let archive = abacus_release(&program);
    let (_server, url) = serve(archive.clone()).await;
    let unpacked = program.len() as u64 + 15;
    let ctx = fixture.context(
        "abacusai",
        artifact(&url, &archive, ArtifactKind::TarGz, Some(unpacked)),
    );

    let installation = run(&ctx).await.unwrap();

    assert_eq!(installation.executable, installation.dir.join("abacusai"));
    assert!(installation
        .dir
        .join("abacusai-linux-x64.sigstore")
        .is_file());
    assert_eq!(fixture.entries("abacusai"), [VERSION]);
}

#[tokio::test]
async fn an_abacus_program_that_reports_another_version_is_discarded() {
    let fixture = Fixture::new();
    let program = abacus_says("9.9.9");
    let archive = abacus_release(&program);
    let (_server, url) = serve(archive.clone()).await;
    let ctx = fixture.context(
        "abacusai",
        artifact(
            &url,
            &archive,
            ArtifactKind::TarGz,
            Some(program.len() as u64 + 15),
        ),
    );

    let error = run(&ctx).await.unwrap_err();

    assert!(
        matches!(
            error,
            InstallError::SmokeFailed {
                reason: "version_mismatch"
            }
        ),
        "{error:?}"
    );
    assert!(fixture.entries("abacusai").is_empty(), "nothing is kept");
}

#[tokio::test]
async fn an_abacus_windows_zip_is_installed_and_its_exe_found_by_the_platform_key() {
    let fixture = Fixture::new();
    let program = abacus_says(VERSION);
    let archive = abacus_windows_release(&program);
    let (_server, url) = serve(archive.clone()).await;
    let mut ctx = fixture.context(
        "abacusai",
        artifact(
            &url,
            &archive,
            ArtifactKind::Zip,
            Some(program.len() as u64 + 15),
        ),
    );
    ctx.platform = PlatformKey::Win32X64;

    let installation = run(&ctx).await.unwrap();

    assert_eq!(
        installation.executable,
        installation.dir.join("abacusai.exe")
    );
    assert!(installation
        .dir
        .join("abacusai-win32-x64.sigstore")
        .is_file());
    assert_eq!(fixture.entries("abacusai"), [VERSION]);
}

#[tokio::test]
async fn an_abacus_windows_zip_with_an_entry_that_leaves_the_folder_is_refused_and_leaves_nothing()
{
    for escaping in ["../escape.txt", "/escape.txt"] {
        let fixture = Fixture::new();
        let program = abacus_says(VERSION);
        let archive = zipped(|w| {
            add_zipped(w, "abacusai.exe", 0o755, &program);
            add_zipped(w, escaping, 0o644, b"evil");
        });
        let (_server, url) = serve(archive.clone()).await;
        let mut ctx = fixture.context(
            "abacusai",
            artifact(
                &url,
                &archive,
                ArtifactKind::Zip,
                Some(program.len() as u64 + 4),
            ),
        );
        ctx.platform = PlatformKey::Win32X64;

        let error = run(&ctx).await.err().unwrap();

        assert!(
            matches!(error, InstallError::UnpackRefused { .. }),
            "{escaping}: {error:?}"
        );
        assert!(fixture.entries("abacusai").is_empty(), "{escaping}");
        assert!(
            !fixture.dir.path().join("escape.txt").exists(),
            "{escaping}"
        );
    }
}
