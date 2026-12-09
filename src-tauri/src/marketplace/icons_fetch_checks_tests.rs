//! Which icons are accepted or refused and which addresses are called.

use super::*;

#[tokio::test]
async fn png_jpeg_and_webp_are_accepted_by_their_bytes_and_arrive_as_png() {
    let market = TestMarketplace::start().await;
    serve(
        &market,
        "/a.png",
        real(ImageFormat::Png),
        "application/octet-stream",
    )
    .await;
    serve(&market, "/b.jpg", real(ImageFormat::Jpeg), "text/plain").await;
    serve(&market, "/c.webp", real(ImageFormat::WebP), "image/webp").await;
    let (net, _) = network(&[("icons.example", &[PUBLIC])]);
    let base = format!("http://icons.example:{}/api", port(&market));
    for route in ["/a.png", "/b.jpg", "/c.webp"] {
        let url = format!("http://icons.example:{}{route}", port(&market));
        let data = Icons::default().load(&net, &base, &url).await.expect(route);
        assert_eq!(decoded(&data).dimensions(), (8, 8), "{route}");
    }
}

#[tokio::test]
async fn svg_html_and_a_lying_content_type_are_refused() {
    let market = TestMarketplace::start().await;
    serve(
        &market,
        "/x.svg",
        b"<svg xmlns='http://www.w3.org/2000/svg'><script>1</script></svg>".to_vec(),
        "image/svg+xml",
    )
    .await;
    serve(
        &market,
        "/y.png",
        b"<html><script>alert(1)</script></html>".to_vec(),
        "image/png",
    )
    .await;
    serve(&market, "/z.png", Vec::new(), "image/png").await;
    let (net, _) = network(&[("icons.example", &[PUBLIC])]);
    let base = format!("http://icons.example:{}", port(&market));
    for route in ["/x.svg", "/y.png", "/z.png"] {
        let url = format!("{base}{route}");
        let refusal = fetch(&net, &base, &url).await.expect_err(route);
        assert_eq!(refusal, IconRefusal::NotAnImage, "{route}");
    }
}

#[tokio::test]
async fn the_size_limit_is_exact() {
    let market = TestMarketplace::start().await;
    let mut exact = PNG.to_vec();
    exact.resize(ICON_MAX_BYTES, 0);
    let mut over = PNG.to_vec();
    over.resize(ICON_MAX_BYTES + 1, 0);
    serve(&market, "/exact.png", exact, "image/png").await;
    serve(&market, "/over.png", over, "image/png").await;
    let (net, _) = network(&[("icons.example", &[PUBLIC])]);
    let base = format!("http://icons.example:{}", port(&market));
    assert!(fetch(&net, &base, &format!("{base}/exact.png"))
        .await
        .is_ok());
    assert_eq!(
        fetch(&net, &base, &format!("{base}/over.png"))
            .await
            .expect_err("over"),
        IconRefusal::TooLarge
    );
}

#[tokio::test]
async fn no_login_goes_with_the_request() {
    let market = TestMarketplace::start().await;
    serve(&market, "/a.png", PNG.to_vec(), "image/png").await;
    let (net, _) = network(&[("icons.example", &[PUBLIC])]);
    let base = format!("http://icons.example:{}", port(&market));
    fetch(&net, &base, &format!("{base}/a.png"))
        .await
        .expect("icon");
    let request = market.requests().await.remove(0);
    assert!(request.headers.get("authorization").is_none());
    assert!(request.headers.get("cookie").is_none());
}

#[tokio::test]
async fn a_name_that_resolves_to_the_local_network_is_not_called() {
    let market = TestMarketplace::start().await;
    serve(&market, "/a.png", PNG.to_vec(), "image/png").await;
    let (net, connected) = network(&[
        ("loop.example", &["127.0.0.1"]),
        ("lan.example", &["192.168.1.20"]),
        ("meta.example", &["169.254.169.254"]),
        ("six.example", &["::1"]),
        ("ula.example", &["fd00::1"]),
        ("mixed.example", &[PUBLIC, "10.0.0.5"]),
        ("gone.example", &[]),
    ]);
    for host in ["loop", "lan", "meta", "six", "ula", "mixed", "gone"] {
        // The marketplace itself is on the same origin and still gets no exception (R12).
        let base = format!("http://{host}.example:{}", port(&market));
        let refusal = fetch(&net, &base, &format!("{base}/a.png"))
            .await
            .expect_err(host);
        assert_eq!(refusal, IconRefusal::Destination, "{host}");
    }
    assert!(market.requests().await.is_empty(), "no request went out");
    assert!(
        connected.lock().expect("lock").is_empty(),
        "nothing was connected to"
    );
}

#[tokio::test]
async fn an_address_that_is_a_private_ip_literal_is_not_called() {
    let market = TestMarketplace::start().await;
    serve(&market, "/a.png", PNG.to_vec(), "image/png").await;
    let (net, _) = network(&[]);
    let local = format!("http://127.0.0.1:{}", port(&market));
    assert_eq!(
        fetch(&net, &local, &format!("{local}/a.png"))
            .await
            .expect_err("literal"),
        IconRefusal::Destination
    );
    assert!(market.requests().await.is_empty());
}

#[tokio::test]
async fn the_resolved_address_is_pinned_for_the_connection() {
    let market = TestMarketplace::start().await;
    serve(&market, "/a.png", PNG.to_vec(), "image/png").await;
    let (net, connected) = network(&[("icons.example", &[PUBLIC, "93.184.216.35"])]);
    let base = format!("http://icons.example:{}", port(&market));
    fetch(&net, &base, &format!("{base}/a.png"))
        .await
        .expect("icon");
    // `icons.example` does not exist in the real DNS: the request could only have worked through
    // the address that was checked and pinned.
    assert_eq!(connected.lock().expect("lock").as_slice(), [ip(PUBLIC)]);
    assert_eq!(market.hits("/a.png").await, 1);
}
