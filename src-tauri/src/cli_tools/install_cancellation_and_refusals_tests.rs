//! Cancelling an install, refusing a second install, too little free space and unsupported platforms.

use super::*;

#[tokio::test]
async fn a_cancelled_install_stops_at_once_and_removes_what_it_made() {
    let fixture = Fixture::new();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/tool"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(reports(VERSION))
                .set_delay(Duration::from_secs(30)),
        )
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
    let token = CancellationToken::new();
    let canceller = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        canceller.cancel();
    });

    let started = std::time::Instant::now();
    let result = install(&ctx, &token, |_| {}).await;

    assert_eq!(result.unwrap_err(), InstallError::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(fixture.entries("claude").is_empty());
}

#[tokio::test]
async fn a_second_install_of_the_same_tool_in_the_vault_is_refused_while_one_runs() {
    let fixture = Fixture::new();
    let body = reports(VERSION);
    let (_server, url) = serve(body.clone()).await;
    let ctx = fixture.context("claude", artifact(&url, &body, ArtifactKind::File, None));
    fs::create_dir_all(&ctx.vendor_dir).unwrap();

    let held = lock(&ctx.vendor_dir).unwrap();
    assert_eq!(run(&ctx).await.unwrap_err(), InstallError::Locked);
    assert!(fixture.entries("claude").is_empty());
    let inherited_descriptor = held.0.try_clone().unwrap();
    drop(held);

    run(&ctx).await.expect("the lock ends with its holder");
    drop(inherited_descriptor);
}

#[tokio::test]
async fn too_little_free_space_is_refused_before_anything_is_downloaded() {
    let fixture = Fixture::new();
    let server = MockServer::start().await;
    let body = reports(VERSION);
    let mut huge = artifact(
        &format!("{}/tool", server.uri()),
        &body,
        ArtifactKind::File,
        None,
    );
    huge.size = u64::MAX / 4;
    let ctx = fixture.context("claude", huge);

    let error = run(&ctx).await.unwrap_err();

    assert!(matches!(error, InstallError::NoSpace { .. }), "{error:?}");
    assert_eq!(error.code(), "cli_tools.no_space");
    assert!(server.received_requests().await.unwrap().is_empty());
    assert!(fixture.entries("claude").is_empty());
}

#[tokio::test]
async fn a_vendor_without_a_program_for_the_platform_is_unsupported() {
    let fixture = Fixture::new();
    let catalog = Catalog::parse(
        r#"{"schema":1,"vendors":[{"vendor":"solo","display_name":"Solo",
        "download_hosts":["dl.example.com"],"executable":{"linux-x64":"solo"},
        "config_env":"SOLO_HOME","versions":[{"version":"1.0.0","platforms":{"linux-x64":
        {"url":"https://dl.example.com/solo","sha256":"0000000000000000000000000000000000000000000000000000000000000001",
        "size":10,"kind":"file"}}}]}]}"#,
    )
    .unwrap();
    let body = reports(VERSION);
    let mut ctx = fixture.context(
        "claude",
        artifact("http://127.0.0.1:9/x", &body, ArtifactKind::File, None),
    );
    ctx.vendor = Arc::new(catalog.vendor("solo").unwrap().clone());
    ctx.platform = PlatformKey::Win32X64;

    assert_eq!(
        run(&ctx).await.unwrap_err(),
        InstallError::UnsupportedPlatform
    );
}
