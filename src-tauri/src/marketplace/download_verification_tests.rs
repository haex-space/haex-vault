//! What a bundle download accepts and refuses, and how it is verified.

use super::*;

#[tokio::test]
async fn a_bundle_arrives_whole_and_its_progress_only_grows() {
    let bytes = b"a bundle of some bytes".to_vec();
    let fixture = Fixture::serving(&bytes, &bytes).await;

    let (result, progress) = fixture.download().await;

    assert_eq!(result.unwrap(), bytes);
    let last = progress.last().expect("at least the final report");
    assert_eq!(
        (last.loaded, last.total),
        (bytes.len() as u64, bytes.len() as u64)
    );
    assert!(progress
        .windows(2)
        .all(|pair| pair[0].loaded <= pair[1].loaded));
}

#[tokio::test]
async fn the_checksum_is_compared_without_regard_to_case() {
    let bytes = b"bytes".to_vec();
    let mut answer = answer_for(&bytes);
    answer["bundleHash"] = json!(sha256(&bytes).to_ascii_uppercase());
    let fixture = Fixture::new(listed(&bytes, None), answer).await;
    fixture
        .files
        .reply(
            "/bundle.xt",
            ResponseTemplate::new(200).set_body_bytes(bytes.clone()),
        )
        .await;

    assert_eq!(fixture.download().await.0.unwrap(), bytes);
}

#[tokio::test]
async fn other_bytes_than_the_checksum_names_are_refused() {
    let promised = b"the bundle the marketplace describes".to_vec();
    let mut served = promised.clone();
    served[4] ^= 0x01;
    let fixture = Fixture::serving(&served, &promised).await;

    let (result, _) = fixture.download().await;

    assert_eq!(reason(result.unwrap_err()), kinds::HASH_MISMATCH);
}

#[tokio::test]
async fn fewer_bytes_than_promised_are_refused() {
    let promised = vec![7u8; 40];
    let fixture = Fixture::serving(&promised[..25], &promised).await;

    assert_eq!(
        reason(fixture.download().await.0.unwrap_err()),
        kinds::SIZE_MISMATCH
    );
}

#[tokio::test]
async fn more_bytes_than_promised_are_refused() {
    let promised = vec![7u8; 40];
    let mut served = promised.clone();
    served.extend_from_slice(&[7u8; 10]);
    let fixture = Fixture::serving(&served, &promised).await;

    assert_eq!(
        reason(fixture.download().await.0.unwrap_err()),
        kinds::SIZE_MISMATCH
    );
}

#[tokio::test]
async fn a_version_without_checksum_is_not_downloaded() {
    let bytes = b"bytes".to_vec();
    let mut without = listed(&bytes, None);
    without["bundleHash"] = Value::Null;
    let fixture = Fixture::new(without, answer_for(&bytes)).await;

    let (result, _) = fixture.download().await;

    assert_eq!(reason(result.unwrap_err()), kinds::NO_HASH);
    assert_eq!(fixture.market.hits("/extensions/tetris/download").await, 0);
    assert!(fixture.files.requests().await.is_empty());
}

#[tokio::test]
async fn an_incompatible_version_is_not_downloaded() {
    let bytes = b"bytes".to_vec();
    let fixture = Fixture::new(listed(&bytes, Some("99.0.0")), answer_for(&bytes)).await;

    let (result, _) = fixture.download().await;

    assert_eq!(reason(result.unwrap_err()), kinds::INCOMPATIBLE_VERSION);
    assert!(fixture.files.requests().await.is_empty());
}

#[tokio::test]
async fn a_version_the_marketplace_does_not_list_is_not_found() {
    let bytes = b"bytes".to_vec();
    let fixture = Fixture::serving(&bytes, &bytes).await;

    let result = download_bundle(
        Http::default(),
        &fixture.source(),
        SLUG,
        "9.9.9",
        &app_version(),
        &CancellationToken::new(),
        &mut |_| {},
    )
    .await;

    assert_eq!(reason(result.unwrap_err()), kinds::NOT_FOUND);
}

#[tokio::test]
async fn a_slug_that_is_no_path_segment_never_leaves_the_host() {
    let bytes = b"bytes".to_vec();
    let fixture = Fixture::serving(&bytes, &bytes).await;

    let result = download_bundle(
        Http::default(),
        &fixture.source(),
        "../admin",
        VERSION,
        &app_version(),
        &CancellationToken::new(),
        &mut |_| {},
    )
    .await;

    assert_eq!(reason(result.unwrap_err()), kinds::NOT_FOUND);
    assert!(fixture.market.requests().await.is_empty());
}

#[tokio::test]
async fn an_address_beyond_the_limit_is_refused_before_a_byte_is_loaded() {
    let bytes = b"bytes".to_vec();
    let mut answer = answer_for(&bytes);
    answer["bundleSize"] = json!(ARCHIVE_BYTES + 1);
    let mut huge = listed(&bytes, None);
    huge["bundleSize"] = json!(ARCHIVE_BYTES + 1);
    let fixture = Fixture::new(huge, answer).await;

    let (result, _) = fixture.download().await;

    assert_eq!(reason(result.unwrap_err()), kinds::TOO_LARGE);
    assert!(fixture.files.requests().await.is_empty());
}

#[tokio::test]
async fn the_file_host_sees_no_login_and_no_marketplace_header() {
    let bytes = b"bytes".to_vec();
    let fixture = Fixture::serving(&bytes, &bytes).await;
    fixture.download().await.0.unwrap();

    let marketplace = fixture.market.requests().await;
    assert!(
        marketplace
            .iter()
            .all(|r| r.headers.contains_key("x-platform")),
        "the marketplace is asked the way the contract says"
    );
    let files = fixture.files.requests().await;
    assert_eq!(files.len(), 1);
    for name in ["authorization", "x-platform", "x-app-version", "cookie"] {
        assert!(
            !files[0].headers.contains_key(name),
            "the signed address must not get `{name}`"
        );
    }
}

#[tokio::test]
async fn a_marketplace_that_requires_a_login_over_http_is_not_asked() {
    let bytes = b"bytes".to_vec();
    let fixture = Fixture::serving(&bytes, &bytes).await;
    let mut source = fixture.source();
    source.auth = Some(crate::marketplace::client::AuthHeader::bearer("secret"));
    // A loopback address would be allowed in a debug build (research R15); this one is not.
    source.base_url = "http://marketplace.invalid".to_owned();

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

    assert_eq!(reason(result.unwrap_err()), kinds::INSECURE_CREDENTIALS);
    assert!(fixture.market.requests().await.is_empty());
}
