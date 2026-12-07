//! The icons of the catalog (T022): what is an image, which addresses are refused, that nothing but
//! a public address is called, and the cache and the limit of parallel loads.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use wiremock::ResponseTemplate;

use super::*;
use crate::marketplace::test_support::TestMarketplace;

#[path = "icons_cache_and_shrinking_tests.rs"]
mod cache_and_shrinking;
#[path = "icons_fetch_checks_tests.rs"]
mod fetch_checks;
#[path = "icons_redirects_and_addresses_tests.rs"]
mod redirects_and_addresses;

const PUBLIC: &str = "93.184.216.34";

fn ip(text: &str) -> IpAddr {
    text.parse().expect("ip")
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF";
const WEBP: &[u8] = b"RIFF\x24\0\0\0WEBPVP8 ";

/// A real PNG of `width` × `height`: opaque on the left half, fully transparent on the right.
fn real_png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_fn(width, height, |x, y| {
        let alpha = if x < width / 2 { 255 } else { 0 };
        image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, alpha])
    });
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .expect("png");
    png
}

/// A real 8 × 8 image in `format`.
fn real(format: ImageFormat) -> Vec<u8> {
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        8,
        8,
        image::Rgb([200, 100, 50]),
    ));
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), format)
        .expect("encodes");
    bytes
}

/// The image of a `data:image/png;base64,…` URL.
fn decoded(data: &str) -> image::RgbaImage {
    let encoded = data
        .strip_prefix("data:image/png;base64,")
        .expect("a png data url");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .expect("base64");
    image::load_from_memory_with_format(&bytes, ImageFormat::Png)
        .expect("decodes")
        .to_rgba8()
}

/// A network where `table` says what a name resolves to and every connection ends at the local
/// test server, like a public address that happens to be this machine.
fn network(table: &[(&str, &[&str])]) -> (Network, Arc<Mutex<Vec<IpAddr>>>) {
    let table: HashMap<String, Vec<IpAddr>> = table
        .iter()
        .map(|(host, ips)| ((*host).to_owned(), ips.iter().map(|i| ip(i)).collect()))
        .collect();
    let connected = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&connected);
    let net = Network::with(
        move |host, _port| {
            let answer = table.get(&host).cloned().unwrap_or_default();
            Box::pin(async move { answer })
        },
        move |address, port| {
            seen.lock().expect("lock").push(address);
            SocketAddr::new(ip("127.0.0.1"), port)
        },
    );
    (net, connected)
}

fn port(market: &TestMarketplace) -> u16 {
    market.server.address().port()
}

async fn serve(market: &TestMarketplace, route: &str, body: Vec<u8>, content_type: &str) {
    market
        .reply(
            route,
            ResponseTemplate::new(200).set_body_raw(body, content_type),
        )
        .await;
}
