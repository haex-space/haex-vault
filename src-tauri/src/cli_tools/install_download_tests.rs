//! Downloading, checking, unpacking and publishing a program, and how bad downloads, errors and unreachable hosts end.

use super::*;

#[tokio::test]
async fn a_program_is_downloaded_checked_started_and_published() {
    let fixture = Fixture::new();
    let body = reports(VERSION);
    let (_server, url) = serve(body.clone()).await;
    let ctx = fixture.context("claude", artifact(&url, &body, ArtifactKind::File, None));
    let seen: Arc<Mutex<Vec<Progress>>> = Arc::default();
    let sink = seen.clone();

    let installation = install(&ctx, &CancellationToken::new(), move |p| {
        sink.lock().unwrap().push(p);
    })
    .await
    .unwrap();

    assert_eq!(installation.version, VERSION);
    assert_eq!(
        installation.executable,
        fixture.vendor_dir("claude").join(VERSION).join("claude")
    );
    assert!(!installation.confirmed);
    assert_eq!(fs::read(&installation.executable).unwrap(), body);
    assert_eq!(
        fixture.entries("claude"),
        [VERSION],
        "no staging folder is left"
    );
    let marker = InstallMarker::read(&installation.dir).unwrap();
    assert_eq!(marker.sha256, sha256_bytes_hex(&body));
    assert_eq!(marker.platform, "linux-x64");
    assert_eq!(marker.executable_size, body.len() as u64);
    assert!(installation.dir.join(MARKER_FILE).is_file());

    let phases: Vec<Phase> = seen.lock().unwrap().iter().map(|p| p.phase).collect();
    let mut firsts: Vec<Phase> = Vec::new();
    for phase in phases {
        if firsts.last() != Some(&phase) {
            firsts.push(phase);
        }
    }
    assert_eq!(
        firsts,
        [
            Phase::Downloading,
            Phase::Verifying,
            Phase::Unpacking,
            Phase::Publishing
        ]
    );
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .any(|p| p.phase == Phase::Downloading && p.bytes_done == body.len() as u64));

    // The start check ran in a run folder of the vault, which is gone again.
    let run_root = fixture.dir.path().join("home").join("run");
    assert_eq!(fs::read_dir(run_root).map(|d| d.count()).unwrap_or(0), 0);
}

#[tokio::test]
async fn a_package_is_unpacked_and_its_program_found_at_the_catalog_path() {
    let fixture = Fixture::new();
    let program = reports(VERSION);
    let archive = tar_gz(|b| {
        add(b, "codex-package.json", 0o644, br#"{"layoutVersion":1}"#);
        add(b, "bin/codex", 0o755, &program);
    });
    let (_server, url) = serve(archive.clone()).await;
    let unpacked = 2 + program.len() as u64;
    let ctx = fixture.context(
        "codex",
        artifact(&url, &archive, ArtifactKind::TarGz, Some(unpacked)),
    );

    let installation = run(&ctx).await.unwrap();

    assert_eq!(
        installation.executable,
        installation.dir.join("bin").join("codex")
    );
    assert!(installation.dir.join("codex-package.json").is_file());
    assert!(
        !installation.dir.join(DOWNLOAD_FILE).exists(),
        "the archive is removed"
    );
    assert_eq!(fixture.entries("codex"), [VERSION]);
}

#[tokio::test]
async fn a_download_that_differs_from_the_list_is_never_unpacked_or_run() {
    let fixture = Fixture::new();
    // The program would leave a trace if it ran.
    let marker = fixture.dir.path().join("ran");
    let body = script(&format!(
        "touch {}\necho \"tool {VERSION}\"",
        marker.display()
    ));
    let (_server, url) = serve(body.clone()).await;
    let mut listed = artifact(&url, &body, ArtifactKind::File, None);
    listed.sha256 = sha256_bytes_hex(b"the file the list was made for");
    let ctx = fixture.context("claude", listed);

    let error = run(&ctx).await.unwrap_err();

    assert_eq!(error, InstallError::IntegrityMismatch);
    assert_eq!(error.code(), "cli_tools.integrity_mismatch");
    assert!(
        !marker.exists(),
        "a download that fails its check is not run"
    );
    assert!(
        fixture.entries("claude").is_empty(),
        "{:?}",
        fixture.entries("claude")
    );
}

#[tokio::test]
async fn a_download_of_another_size_than_listed_is_an_integrity_failure() {
    let fixture = Fixture::new();
    let body = reports(VERSION);
    let (_server, url) = serve(body.clone()).await;
    let mut listed = artifact(&url, &body, ArtifactKind::File, None);
    listed.size += 1;
    let ctx = fixture.context("claude", listed);
    assert_eq!(
        run(&ctx).await.unwrap_err(),
        InstallError::IntegrityMismatch
    );
    assert!(fixture.entries("claude").is_empty());
}

/// An answer that never ends.
async fn endless_server() -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/tool", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let _ = socket.read(&mut [0u8; 2048]).await;
        let head = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n";
        let mut answer = socket.write_all(head).await;
        let chunk = [b"1000\r\n".as_slice(), &[0u8; 4096], b"\r\n"].concat();
        while answer.is_ok() {
            answer = socket.write_all(&chunk).await;
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    });
    url
}

#[tokio::test]
async fn a_download_that_never_ends_is_stopped_and_discarded() {
    for signed in [false, true] {
        let fixture = Fixture::new();
        let url = endless_server().await;
        let mut listed = artifact(&url, &reports(VERSION), ArtifactKind::File, None);
        listed.proof = signed.then(|| crate::cli_tools::catalog::BundleProof {
            bundle: "tool.sigstore".into(),
            identity: "identity".into(),
            issuer: "issuer".into(),
        });
        let ctx = fixture.context("claude", listed);

        let error = tokio::time::timeout(std::time::Duration::from_secs(10), run(&ctx))
            .await
            .expect("the download is stopped")
            .unwrap_err();

        assert_eq!(error, InstallError::IntegrityMismatch, "signed: {signed}");
        assert!(
            fixture.entries("claude").is_empty(),
            "{:?}",
            fixture.entries("claude")
        );
    }
}

#[tokio::test]
async fn an_error_answer_names_its_status_and_leaves_nothing() {
    let fixture = Fixture::new();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/tool"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let body = reports(VERSION);
    let ctx = fixture.context(
        "claude",
        artifact(
            &format!("{}/tool", server.uri()),
            &body,
            ArtifactKind::File,
            None,
        ),
    );

    let error = run(&ctx).await.unwrap_err();

    assert_eq!(
        error,
        InstallError::ServerError {
            status: "404".into()
        }
    );
    assert!(fixture.entries("claude").is_empty());
}

#[tokio::test]
async fn a_host_that_cannot_be_reached_is_offline() {
    let fixture = Fixture::new();
    // A port that was free a moment ago and has no listener now.
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().port()
    };
    let body = reports(VERSION);
    let ctx = fixture.context(
        "claude",
        artifact(
            &format!("http://127.0.0.1:{port}/tool"),
            &body,
            ArtifactKind::File,
            None,
        ),
    );

    assert_eq!(run(&ctx).await.unwrap_err(), InstallError::Offline);
    assert!(fixture.entries("claude").is_empty());
}

#[tokio::test]
async fn a_body_that_is_cut_off_leaves_no_half_version_and_no_partial_file() {
    let fixture = Fixture::new();
    let url = cut_off_server(2000, 300).await;
    let body = vec![b'x'; 2000];
    let ctx = fixture.context("claude", artifact(&url, &body, ArtifactKind::File, None));

    let error = run(&ctx).await.unwrap_err();

    assert_eq!(error, InstallError::Offline);
    assert!(
        fixture.entries("claude").is_empty(),
        "{:?}",
        fixture.entries("claude")
    );
}

#[tokio::test]
async fn a_package_of_an_unknown_layout_is_refused_before_it_is_published() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(
        dir.path().join("codex-package.json"),
        r#"{"layoutVersion":2}"#,
    )
    .unwrap();
    let expected = crate::cli_tools::catalog::Catalog::shipped()
        .vendor("codex")
        .unwrap()
        .layout
        .clone()
        .expect("codex names its layout");
    assert!(matches!(
        super::super::layout::check(dir.path(), &expected),
        Err(InstallError::UnpackRefused { .. })
    ));
    std::fs::write(
        dir.path().join("codex-package.json"),
        r#"{"layoutVersion":1}"#,
    )
    .unwrap();
    assert_eq!(super::super::layout::check(dir.path(), &expected), Ok(()));
}
