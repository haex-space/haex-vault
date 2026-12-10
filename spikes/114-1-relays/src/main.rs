//! Spike 114 S1 (throwaway): what the operator's relays do with the host's traffic.
//!
//! Reads the relays from `AH_SPIKE_RELAYS` (comma separated) and prints results per relay *number*,
//! never the address. `--local` measures an in-process relay instead, to check the probe itself.
//!
//! Per relay: the round-trip time of a sealed-sized event (publish by A until B's live subscription
//! delivers it), the largest event accepted, the publish rate before the relay refuses, whether an
//! expiration mark (NIP-40) is honoured, and whether an ephemeral (non-stored) event passes live and
//! is not stored.

use std::time::{Duration, Instant};

use base64::Engine;
use futures::StreamExt;
use nostr_sdk::client::{Client, ClientNotification};
use nostr_sdk::local_relay::LocalRelayBuilder;
use nostr_sdk::prelude::*;
use rand::RngCore;

const WAIT: Duration = Duration::from_secs(10);
/// The kind of a sealed host message (a gift wrap).
const SEALED: u16 = 1059;
/// An ephemeral kind (NIP-01: 20000 to 29999 are not stored).
const EPHEMERAL: u16 = 21059;

fn content(bytes: usize) -> String {
    // Random base64, as a sealed message is: incompressible, the length the relay sees.
    let mut raw = vec![0u8; bytes * 3 / 4];
    rand::thread_rng().fill_bytes(&mut raw);
    base64::engine::general_purpose::STANDARD.encode(raw)
}

fn event(keys: &Keys, kind: u16, to: PublicKey, bytes: usize, expires: Option<u64>) -> Event {
    let mut builder = EventBuilder::new(Kind::Custom(kind), content(bytes)).tag(Tag::public_key(to));
    if let Some(at) = expires {
        builder = builder.tag(Tag::expiration(Timestamp::from_secs(at)));
    }
    builder.finalize(keys).expect("signed")
}

async fn client(url: &str) -> Client {
    let client = Client::builder().build();
    client.add_relay(url).await.expect("relay url");
    client.connect().and_wait(WAIT).await;
    client
}

/// Publishes `event` through `a`; `Ok` when the relay accepted it, else its message.
async fn publish(a: &Client, event: &Event) -> Result<(), String> {
    match a.send_event(event).await {
        Ok(output) if !output.success.is_empty() => Ok(()),
        Ok(output) => Err(output.failed.into_values().next().unwrap_or_default()),
        Err(error) => Err(error.to_string()),
    }
}

/// Waits until `b` delivers the event `id` live; how long it took from `since`.
async fn arrival(
    notifications: &mut (impl futures::Stream<Item = ClientNotification> + Unpin),
    id: EventId,
    since: Instant,
) -> Option<Duration> {
    tokio::time::timeout(WAIT, async {
        while let Some(note) = notifications.next().await {
            if let ClientNotification::Event { event, .. } = note {
                if event.id == id {
                    return Some(since.elapsed());
                }
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
}

/// Asks the relay through a fresh connection, so no client-side cache answers.
async fn stored(url: &str, id: EventId) -> bool {
    let c = client(url).await;
    c.fetch_events(Filter::new().id(id))
        .timeout(WAIT)
        .await
        .map(|events| events.into_iter().any(|e| e.id == id))
        .unwrap_or(false)
}

fn ms(d: Duration) -> String {
    format!("{} ms", d.as_millis())
}

async fn measure(number: usize, url: &str) {
    println!("## relay {number}");
    let (ka, kb) = (Keys::generate(), Keys::generate());
    let (a, b) = (client(url).await, client(url).await);
    let mut notifications = b.notifications();
    let filter = Filter::new()
        .kinds([Kind::Custom(SEALED), Kind::Custom(EPHEMERAL)])
        .pubkey(kb.public_key())
        .limit(0);
    if let Err(error) = b.subscribe(filter).await {
        println!("subscribe failed: {error}");
        return;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;

    // 1. Round trip of a 4 KiB sealed event, 20 times one after the other.
    let mut times = Vec::new();
    for _ in 0..20 {
        let e = event(&ka, SEALED, kb.public_key(), 4096, None);
        let start = Instant::now();
        if let Err(error) = publish(&a, &e).await {
            println!("rtt: publish refused: {error}");
            break;
        }
        match arrival(&mut notifications, e.id, start).await {
            Some(d) => times.push(d),
            None => println!("rtt: an event did not arrive within {WAIT:?}"),
        }
    }
    times.sort();
    if !times.is_empty() {
        let at = |q: f64| times[((times.len() - 1) as f64 * q).round() as usize];
        println!(
            "rtt 4 KiB: n={} min {} median {} p95 {} max {}",
            times.len(),
            ms(times[0]),
            ms(at(0.5)),
            ms(at(0.95)),
            ms(*times.last().unwrap())
        );
    }

    // 2. The largest event accepted (content bytes; the event adds about 300 bytes).
    for kib in [16, 32, 48, 60, 64, 96, 128, 256, 512, 1024] {
        let e = event(&ka, SEALED, kb.public_key(), kib * 1024, None);
        let size = e.as_json().len();
        let start = Instant::now();
        match publish(&a, &e).await {
            Ok(()) => {
                let live = arrival(&mut notifications, e.id, start).await;
                println!(
                    "size {kib} KiB (event {size} B): accepted, live {}",
                    live.map_or("no".to_owned(), ms)
                );
            }
            Err(error) => println!("size {kib} KiB (event {size} B): refused: {error}"),
        }
    }

    // 3. Publish rate: bursts of 1 KiB events at a rising rate for 5 s each.
    for per_second in [5u64, 10, 20, 50, 100] {
        let total = per_second * 5;
        let (mut ok, mut refused, mut first_refusal) = (0, 0, None);
        let start = Instant::now();
        for n in 0..total {
            let due = start + Duration::from_millis(n * 1000 / per_second);
            tokio::time::sleep_until(due.into()).await;
            let e = event(&ka, SEALED, kb.public_key(), 1024, None);
            match publish(&a, &e).await {
                Ok(()) => ok += 1,
                Err(error) => {
                    refused += 1;
                    first_refusal.get_or_insert(error);
                }
            }
        }
        println!(
            "rate {per_second}/s for 5 s: accepted {ok}, refused {refused}{}",
            first_refusal.map(|e| format!(" (first: {e})")).unwrap_or_default()
        );
        if refused * 5 > total {
            break;
        }
    }
    tokio::time::sleep(Duration::from_secs(5)).await;

    // 4. Expiration (NIP-40): one that expires in 5 s, and one already expired.
    let now = Timestamp::now().as_secs();
    let soon = event(&ka, SEALED, kb.public_key(), 1024, Some(now + 5));
    let past = event(&ka, SEALED, kb.public_key(), 1024, Some(now - 60));
    println!("expiring in 5 s: publish {:?}", publish(&a, &soon).await.map(|()| "accepted"));
    println!("already expired: publish {:?}", publish(&a, &past).await.map(|()| "accepted"));
    println!("expiring in 5 s: stored right after: {}", stored(url, soon.id).await);
    tokio::time::sleep(Duration::from_secs(10)).await;
    println!("expiring in 5 s: stored 10 s later: {}", stored(url, soon.id).await);
    println!("already expired: stored: {}", stored(url, past.id).await);

    // 5. An ephemeral event: delivered live, not stored.
    let e = event(&ka, EPHEMERAL, kb.public_key(), 4096, None);
    let start = Instant::now();
    match publish(&a, &e).await {
        Ok(()) => {
            let live = arrival(&mut notifications, e.id, start).await;
            println!(
                "ephemeral kind {EPHEMERAL}: accepted, live {}, stored {}",
                live.map_or("no".to_owned(), ms),
                stored(url, e.id).await
            );
        }
        Err(error) => println!("ephemeral kind {EPHEMERAL}: refused: {error}"),
    }
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::main]
async fn main() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let args: Vec<String> = std::env::args().collect();
    // S5: `--serve <port>` runs a local relay on that port until killed.
    if let Some(i) = args.iter().position(|a| a == "--serve") {
        let port: u16 = args[i + 1].parse().expect("port");
        let relay = LocalRelayBuilder::default().port(port).build();
        relay.run().await.expect("local relay");
        println!("serving on port {port}");
        std::future::pending::<()>().await;
    }
    // `--wrapsize`: the size of a NIP-59 gift wrap (rumor, seal, wrap, as `sync::gift_wrap` builds
    // it) for a JSON plaintext of growing size, to compare with the relays' limits.
    if args.iter().any(|a| a == "--wrapsize") {
        let (sender, recipient) = (Keys::generate(), Keys::generate());
        for bytes in (12 * 1024..=14 * 1024).step_by(128).chain([16 * 1024, 20 * 1024, 24 * 1024]) {
            let text: String = (0..bytes - 40).map(|i| (b'a' + (i % 26) as u8) as char).collect();
            let plain = format!("{{\"v\":1,\"t\":\"step\",\"text\":\"{text}\"}}");
            let rumor = EventBuilder::new(Kind::Custom(24200), plain.clone()).finalize_unsigned(sender.public_key());
            let rumor_json = rumor.as_json();
            let sealed = nostr::nips::nip44::encrypt(sender.secret_key(), &recipient.public_key(), rumor_json, nostr::nips::nip44::Version::V2).unwrap();
            let seal = EventBuilder::new(Kind::Seal, sealed).finalize(&sender).unwrap();
            let onetime = Keys::generate();
            let wrapped = nostr::nips::nip44::encrypt(onetime.secret_key(), &recipient.public_key(), seal.as_json(), nostr::nips::nip44::Version::V2).unwrap();
            let wrap = EventBuilder::new(Kind::GiftWrap, wrapped)
                .tag(Tag::public_key(recipient.public_key()))
                .tag(Tag::expiration(Timestamp::now()))
                .finalize(&onetime)
                .unwrap();
            println!("plaintext {} B -> wrap {} B", plain.len(), wrap.as_json().len());
        }
        return;
    }
    // S5: `--keys` prints a fresh public key (hex) for the phone's subscription tag.
    if args.iter().any(|a| a == "--keys") {
        println!("{}", Keys::generate().public_key().to_hex());
        return;
    }
    // S5: `--publish <hex> <every secs> <count> [url]` sends one event per period, with its send time
    // in milliseconds in the content, to `url` or the relays of AH_SPIKE_RELAYS.
    if let Some(i) = args.iter().position(|a| a == "--publish") {
        let to = PublicKey::from_hex(&args[i + 1]).expect("hex key");
        let every: u64 = args[i + 2].parse().expect("seconds");
        let count: u64 = args[i + 3].parse().expect("count");
        let urls: Vec<String> = match args.get(i + 4) {
            Some(url) => vec![url.clone()],
            None => std::env::var("AH_SPIKE_RELAYS")
                .expect("AH_SPIKE_RELAYS is not set")
                .split(',')
                .map(|u| u.trim().to_owned())
                .filter(|u| !u.is_empty())
                .collect(),
        };
        let keys = Keys::generate();
        let a = Client::builder().build();
        for url in &urls {
            a.add_relay(url.as_str()).await.expect("relay url");
        }
        a.connect().and_wait(WAIT).await;
        for n in 0..count {
            let sent = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time")
                .as_millis();
            let e = EventBuilder::new(Kind::Custom(SEALED), format!("sent={sent} n={n}"))
                .tag(Tag::public_key(to))
                .finalize(&keys)
                .expect("signed");
            let accepted = a.send_event(&e).await.map(|o| o.success.len()).unwrap_or(0);
            println!("{sent} published n={n} accepted by {accepted} of {}", urls.len());
            tokio::time::sleep(Duration::from_secs(every)).await;
        }
        return;
    }
    if args.iter().any(|a| a == "--local") {
        let relay = LocalRelayBuilder::default().build();
        relay.run().await.expect("local relay");
        let url = relay.url().await.to_string();
        measure(0, &url).await;
        return;
    }
    let relays = std::env::var("AH_SPIKE_RELAYS").expect("AH_SPIKE_RELAYS is not set");
    for (n, url) in relays.split(',').map(str::trim).filter(|u| !u.is_empty()).enumerate() {
        let skip = std::env::var("AH_SPIKE_SKIP").unwrap_or_default();
        if skip.split(',').any(|s| s.trim() == (n + 1).to_string()) {
            continue;
        }
        measure(n + 1, url).await;
    }
}
