//! The icon cache, its limits and shrinking of large icons.

use super::*;

#[test]
fn the_kind_of_an_image_is_read_from_its_bytes_only() {
    assert_eq!(image_mime(PNG), Some("image/png"));
    assert_eq!(image_mime(JPEG), Some("image/jpeg"));
    assert_eq!(image_mime(WEBP), Some("image/webp"));
    assert_eq!(image_mime(b"GIF89a"), None);
    assert_eq!(image_mime(b"<svg"), None);
    assert_eq!(image_mime(b"RIFF\0\0\0\0WAVE"), None);
    assert_eq!(image_mime(b""), None);
}

#[tokio::test]
async fn the_cache_serves_the_second_call_without_a_request() {
    let market = TestMarketplace::start().await;
    serve(&market, "/a.png", real_png(8, 8), "image/png").await;
    let (net, _) = network(&[("icons.example", &[PUBLIC])]);
    let base = format!("http://icons.example:{}", port(&market));
    let url = format!("{base}/a.png");
    let icons = Icons::default();
    let first = icons.load(&net, &base, &url).await.expect("first");
    let second = icons.load(&net, &base, &url).await.expect("second");
    assert_eq!(first, second);
    assert_eq!(market.hits("/a.png").await, 1);
}

#[tokio::test]
async fn the_cache_forgets_the_oldest_first() {
    let market = TestMarketplace::start().await;
    for route in ["/1.png", "/2.png", "/3.png"] {
        serve(&market, route, real_png(8, 8), "image/png").await;
    }
    let (net, _) = network(&[("icons.example", &[PUBLIC])]);
    let base = format!("http://icons.example:{}", port(&market));
    let icons = Icons::new(4, 2);
    for route in ["/1.png", "/2.png", "/3.png"] {
        icons
            .load(&net, &base, &format!("{base}{route}"))
            .await
            .expect(route);
    }
    icons
        .load(&net, &base, &format!("{base}/3.png"))
        .await
        .expect("kept");
    icons
        .load(&net, &base, &format!("{base}/1.png"))
        .await
        .expect("loaded again");
    assert_eq!(market.hits("/3.png").await, 1, "the newest was kept");
    assert_eq!(market.hits("/1.png").await, 2, "the oldest was forgotten");
}

#[tokio::test]
async fn a_load_waits_when_all_permits_are_taken() {
    let market = TestMarketplace::start().await;
    serve(&market, "/a.png", real_png(8, 8), "image/png").await;
    let (net, _) = network(&[("icons.example", &[PUBLIC])]);
    let base = format!("http://icons.example:{}", port(&market));
    let url = format!("{base}/a.png");
    let icons = Icons::new(1, 10);
    let held = icons.limit().acquire_owned().await.expect("permit");
    let waiting =
        tokio::time::timeout(Duration::from_millis(100), icons.load(&net, &base, &url)).await;
    assert!(waiting.is_err(), "the load waits for a permit");
    assert!(market.requests().await.is_empty());
    drop(held);
    icons.load(&net, &base, &url).await.expect("now it loads");
}

#[tokio::test]
async fn every_refusal_reads_as_unavailable() {
    let (net, _) = network(&[]);
    let error = Icons::default()
        .load(&net, "https://market.example", "http://127.0.0.1/a.png")
        .await
        .expect_err("refused");
    assert!(matches!(
        error,
        HaexError::Marketplace { ref reason } if reason == crate::marketplace::kinds::ICON_UNAVAILABLE
    ));
}

#[tokio::test]
async fn a_large_icon_arrives_shrunk_to_the_edge_with_its_transparency() {
    let market = TestMarketplace::start().await;
    serve(&market, "/big.png", real_png(1024, 512), "image/png").await;
    let (net, _) = network(&[("icons.example", &[PUBLIC])]);
    let base = format!("http://icons.example:{}", port(&market));

    let data = Icons::default()
        .load(&net, &base, &format!("{base}/big.png"))
        .await
        .expect("loads");

    let icon = decoded(&data);
    assert_eq!(icon.dimensions(), (ICON_EDGE, ICON_EDGE / 2));
    assert_eq!(icon.get_pixel(ICON_EDGE - 1, 0)[3], 0, "transparent stays");
    assert_eq!(icon.get_pixel(0, 0)[3], 255, "opaque stays");
}

#[test]
fn a_small_icon_is_not_enlarged_and_a_jpeg_becomes_a_png() {
    let small = small_png("image/png", &real_png(16, 16)).expect("png");
    let icon = image::load_from_memory_with_format(&small, ImageFormat::Png).expect("decodes");
    assert_eq!((icon.width(), icon.height()), (16, 16));

    let mut jpeg = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::new(300, 300))
        .write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg)
        .expect("jpeg");
    let from_jpeg = small_png("image/jpeg", &jpeg).expect("jpeg is read");
    assert_eq!(image_mime(&from_jpeg), Some("image/png"));
}

#[test]
fn bytes_that_only_start_like_an_image_or_claim_too_many_pixels_are_refused() {
    assert_eq!(small_png("image/png", PNG), Err(IconRefusal::NotAnImage));
    assert_eq!(small_png("image/jpeg", JPEG), Err(IconRefusal::NotAnImage));
    assert_eq!(
        small_png("image/png", &real_png(ICON_MAX_SIDE + 1, 1)),
        Err(IconRefusal::NotAnImage),
        "wider than the host decodes"
    );
}
