//! Limits on the size of a download and how cancelling and closing end it.

use super::*;

#[tokio::test]
async fn a_body_much_larger_than_promised_is_not_read_to_its_end() {
    let total = 200 * 1024 * 1024;
    let (origin, written, server) = flood(total).await;
    let promised = vec![0u8; 1000];
    let market = TestMarketplace::start().await;
    market
        .json(
            &format!("/extensions/{SLUG}"),
            200,
            entry(SLUG, 1, vec![listed(&promised, None)]),
        )
        .await;
    let mut answer = answer_for(&promised);
    answer["downloadUrl"] = json!(format!("{origin}/bundle.xt"));
    market
        .json(&format!("/extensions/{SLUG}/download"), 200, answer)
        .await;
    let source = Source {
        id: "market".into(),
        name: "Market".into(),
        base_url: market.base_url(),
        auth: None,
        unavailable: None,
    };

    let result = download_bundle(
        Http::default(),
        &source,
        SLUG,
        VERSION,
        &app_version(),
        &CancellationToken::new(),
        &mut |_| {},
    )
    .await;

    assert_eq!(reason(result.unwrap_err()), kinds::SIZE_MISMATCH);
    tokio::time::timeout(Duration::from_secs(20), server)
        .await
        .expect("the server notices that the client left")
        .unwrap();
    assert!(
        written.load(Ordering::SeqCst) < total / 2,
        "the host must stop reading, the server wrote {} of {total}",
        written.load(Ordering::SeqCst)
    );
}

#[tokio::test]
async fn cancelling_ends_a_download_that_is_waiting_for_its_bytes() {
    let bytes = b"bytes".to_vec();
    let fixture = Fixture::new(listed(&bytes, None), answer_for(&bytes)).await;
    fixture
        .files
        .reply(
            "/bundle.xt",
            ResponseTemplate::new(200)
                .set_body_bytes(bytes)
                .set_delay(Duration::from_secs(30)),
        )
        .await;
    let downloads = Downloads::default();
    let closing = CancellationToken::new();
    let id = Uuid::new_v4();
    let (cancel, _running) = downloads.begin(id, &closing).unwrap();

    let source = fixture.source();
    let task = tokio::spawn(async move {
        download_bundle(
            Http::default(),
            &source,
            SLUG,
            VERSION,
            &app_version(),
            &cancel,
            &mut |_| {},
        )
        .await
    });
    while fixture.files.requests().await.is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    downloads.cancel(id);

    let result = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("cancelled at once")
        .unwrap();
    assert_eq!(reason(result.unwrap_err()), kinds::DOWNLOAD_CANCELLED);
}

#[tokio::test]
async fn a_closing_vault_ends_a_running_download() {
    let bytes = b"bytes".to_vec();
    let fixture = Fixture::new(listed(&bytes, None), answer_for(&bytes)).await;
    fixture
        .files
        .reply(
            "/bundle.xt",
            ResponseTemplate::new(200)
                .set_body_bytes(bytes)
                .set_delay(Duration::from_secs(30)),
        )
        .await;
    let downloads = Downloads::default();
    let closing = CancellationToken::new();
    let (cancel, _running) = downloads.begin(Uuid::new_v4(), &closing).unwrap();

    let source = fixture.source();
    let task = tokio::spawn(async move {
        download_bundle(
            Http::default(),
            &source,
            SLUG,
            VERSION,
            &app_version(),
            &cancel,
            &mut |_| {},
        )
        .await
    });
    while fixture.files.requests().await.is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    closing.cancel();

    let result = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("ended at once")
        .unwrap();
    assert_eq!(reason(result.unwrap_err()), kinds::DOWNLOAD_CANCELLED);
}

#[test]
fn a_download_id_runs_once_and_is_free_again_when_it_ends() {
    let downloads = Downloads::default();
    let closing = CancellationToken::new();
    let id = Uuid::new_v4();

    let (token, guard) = downloads.begin(id, &closing).unwrap();
    assert!(downloads.begin(id, &closing).is_err());
    assert!(!token.is_cancelled());
    downloads.cancel(id);
    assert!(token.is_cancelled());
    downloads.cancel(Uuid::new_v4());

    drop(guard);
    assert!(downloads.begin(id, &closing).is_ok());
}

#[test]
fn only_https_or_the_scheme_of_the_marketplace_is_a_destination() {
    let https = "https://market.example";
    let http = "http://192.168.1.5:3000";
    let allowed = [
        (https, "https://files.example/a.xt?sig=1"),
        (http, "https://files.example/a.xt"),
        (http, "http://192.168.1.5:9000/a.xt"),
    ];
    for (base, url) in allowed {
        assert!(check_destination(base, url).is_ok(), "{base} -> {url}");
    }
    let refused = [
        (https, "http://files.example/a.xt"),
        (https, "file:///etc/passwd"),
        (http, "ftp://files.example/a.xt"),
        (https, "data:text/plain,hi"),
        (https, "not a url"),
        (https, "https://"),
    ];
    for (base, url) in refused {
        let error = check_destination(base, url).unwrap_err();
        assert_eq!(reason(error), kinds::DESTINATION_REFUSED, "{base} -> {url}");
    }
}
