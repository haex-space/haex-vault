//! Redirects, schemes and public against non-public addresses.

use super::*;

#[tokio::test]
async fn a_redirect_is_resolved_and_checked_again_so_a_changing_dns_answer_does_not_slip_through() {
    let market = TestMarketplace::start().await;
    market
        .redirect(
            "/r.png",
            &format!("http://icons.example:{}/secret.png", port(&market)),
        )
        .await;
    serve(&market, "/secret.png", PNG.to_vec(), "image/png").await;
    // The first answer is public, every later one points into the local network (rebinding).
    let calls = Arc::new(Mutex::new(0u32));
    let counted = Arc::clone(&calls);
    let net = Network::with(
        move |_host, _port| {
            let mut count = counted.lock().expect("lock");
            *count += 1;
            let answer = if *count == 1 {
                ip(PUBLIC)
            } else {
                ip("10.0.0.5")
            };
            Box::pin(async move { vec![answer] })
        },
        |_address, port| SocketAddr::new(ip("127.0.0.1"), port),
    );
    let base = format!("http://icons.example:{}", port(&market));
    let refusal = fetch(&net, &base, &format!("{base}/r.png"))
        .await
        .expect_err("rebinding");
    assert_eq!(refusal, IconRefusal::Destination);
    assert_eq!(
        *calls.lock().expect("lock"),
        2,
        "the redirect was resolved again"
    );
    assert_eq!(market.hits("/r.png").await, 1);
    assert_eq!(
        market.hits("/secret.png").await,
        0,
        "the private target was never called"
    );
}

#[tokio::test]
async fn a_redirect_to_another_origin_must_use_https_and_a_redirect_loop_ends() {
    let market = TestMarketplace::start().await;
    market
        .redirect(
            "/r.png",
            &format!("http://other.example:{}/a.png", port(&market)),
        )
        .await;
    market
        .redirect(
            "/loop.png",
            &format!("http://icons.example:{}/loop.png", port(&market)),
        )
        .await;
    let (net, _) = network(&[
        ("icons.example", &[PUBLIC]),
        ("other.example", &["93.184.216.40"]),
    ]);
    let base = format!("http://icons.example:{}", port(&market));
    assert_eq!(
        fetch(&net, &base, &format!("{base}/r.png"))
            .await
            .expect_err("other origin over http"),
        IconRefusal::Address
    );
    assert_eq!(
        fetch(&net, &base, &format!("{base}/loop.png"))
            .await
            .expect_err("loop"),
        IconRefusal::Fetch
    );
}

#[test]
fn the_scheme_rules_of_one_hop() {
    let source = Url::parse("https://market.example/api")
        .expect("url")
        .origin();
    let ok = |text: &str| check_address(&source, &Url::parse(text).expect("url"));
    assert!(ok("https://img.example/a.png").is_ok());
    assert!(ok("https://market.example/a.png").is_ok());
    assert_eq!(
        ok("http://img.example/a.png"),
        Err(IconRefusal::Address),
        "external http"
    );
    assert_eq!(
        ok("http://market.example/a.png"),
        Err(IconRefusal::Address),
        "another scheme is another origin"
    );
    assert_eq!(ok("ftp://img.example/a.png"), Err(IconRefusal::Address));
    assert_eq!(
        ok("https://user:pw@img.example/a.png"),
        Err(IconRefusal::Address)
    );
    assert_eq!(ok("data:image/png;base64,AAAA"), Err(IconRefusal::Address));
    let plain = Url::parse("http://lan.example:8080").expect("url").origin();
    assert!(check_address(
        &plain,
        &Url::parse("http://lan.example:8080/a.png").expect("url")
    )
    .is_ok());
    assert_eq!(
        check_address(
            &plain,
            &Url::parse("http://lan.example:9090/a.png").expect("url")
        ),
        Err(IconRefusal::Address),
        "another port is another origin"
    );
}

#[test]
fn public_and_non_public_addresses() {
    for public in [
        "8.8.8.8",
        "93.184.216.34",
        "1.1.1.1",
        "172.15.0.1",
        "172.32.0.1",
        "100.63.0.1",
        "2606:4700:4700::1111",
        "::ffff:8.8.8.8",
        "2002:0808:0808::1",
    ] {
        assert!(is_public_ip(ip(public)), "{public}");
    }
    for local in [
        "0.0.0.0",
        "0.1.2.3",
        "10.1.1.1",
        "127.0.0.1",
        "127.255.255.254",
        "100.64.0.1",
        "100.127.255.255",
        "169.254.169.254",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.1.1",
        "192.0.0.1",
        "192.0.2.1",
        "198.18.0.1",
        "198.51.100.1",
        "203.0.113.1",
        "224.0.0.1",
        "239.255.255.250",
        "240.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "fe80::1",
        "fc00::1",
        "fd12::1",
        "ff02::1",
        "2001:db8::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "2002:7f00:0001::1",
        "64:ff9b::1",
    ] {
        assert!(!is_public_ip(ip(local)), "{local}");
    }
}
