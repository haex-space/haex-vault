//! Experiment: can a device reach a peer by trying every relay URL of a shared list?
//!
//! Local iroh relay servers (loopback, no internet). Device B sits on one of them (its home
//! relay). Device A dials B with different address information and we record whether and how
//! fast the connection comes up, and which path it ends on. Every case gets a fresh dialer,
//! because iroh remembers what it learned about a peer.

use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, presets};
use iroh::test_utils::run_relay_server;
use iroh::tls::CaTlsConfig;
use iroh::{Endpoint, EndpointAddr, RelayMap, RelayMode, RelayUrl, SecretKey};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const ALPN: &[u8] = b"experiment/1";
const GIVE_UP: Duration = Duration::from_secs(15);
const SETTLE: Duration = Duration::from_millis(1500);

async fn endpoint(map: RelayMap, key: Option<SecretKey>) -> Res<Endpoint> {
    let mut builder = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Custom(map))
        .alpns(vec![ALPN.to_vec()])
        .ca_tls_config(CaTlsConfig::insecure_skip_verify());
    if let Some(key) = key {
        builder = builder.secret_key(key);
    }
    let ep = builder.bind().await?;
    tokio::time::timeout(GIVE_UP, ep.online()).await?;
    Ok(ep)
}

/// Makes `ep` accept and hold every incoming connection.
fn accept_forever(ep: &Endpoint) {
    let ep = ep.clone();
    tokio::spawn(async move {
        while let Some(incoming) = ep.accept().await {
            tokio::spawn(async move {
                if let Ok(conn) = incoming.await {
                    conn.closed().await;
                }
            });
        }
    });
}

fn merged(maps: &[&RelayMap]) -> RelayMap {
    let all = RelayMap::empty();
    for m in maps {
        all.extend(m);
    }
    all
}

/// The open paths of a connection: `relay`/`ip`, the selected one marked with `*`.
fn kinds(conn: &Connection) -> String {
    conn.paths()
        .iter()
        .map(|p| {
            format!(
                "{}{}",
                if p.is_relay() { "relay" } else { "ip" },
                if p.is_selected() { "*" } else { "" }
            )
        })
        .collect::<Vec<_>>()
        .join("+")
}

struct Outcome {
    ok: bool,
    took: Duration,
    detail: String,
}

async fn dial(map: RelayMap, addr: EndpointAddr, give_up: Duration) -> Res<Outcome> {
    let a = endpoint(map, None).await?;
    let t = Instant::now();
    let outcome = match tokio::time::timeout(give_up, a.connect(addr, ALPN)).await {
        Ok(Ok(conn)) => {
            let took = t.elapsed();
            let first = kinds(&conn);
            tokio::time::sleep(SETTLE).await;
            let detail = format!(
                "paths {first} -> after {} ms {}",
                SETTLE.as_millis(),
                kinds(&conn)
            );
            conn.close(0u8.into(), b"done");
            Outcome {
                ok: true,
                took,
                detail,
            }
        }
        Ok(Err(e)) => Outcome {
            ok: false,
            took: t.elapsed(),
            detail: format!("error: {e}"),
        },
        Err(_) => Outcome {
            ok: false,
            took: t.elapsed(),
            detail: format!("no connection after {} s", give_up.as_secs()),
        },
    };
    a.close().await;
    Ok(outcome)
}

fn show(name: &str, o: &Outcome) {
    println!(
        "{:<78} {:<7} {:>6}  {}",
        name,
        if o.ok { "OK" } else { "FAILED" },
        o.took.as_millis(),
        o.detail
    );
}

#[tokio::main]
async fn main() -> Res<()> {
    let (m1, u1, _s1) = run_relay_server().await?;
    let (m2, u2, _s2) = run_relay_server().await?;
    let (m3, u3, _s3) = run_relay_server().await?;
    let (m4, _u4, _s4) = run_relay_server().await?; // a relay that A's list does not know
    let all = merged(&[&m1, &m2, &m3]);
    let addr_of = |id, urls: &[&RelayUrl]| {
        urls.iter()
            .fold(EndpointAddr::new(id), |a, u| a.with_relay_url((*u).clone()))
    };

    // B's home relay is relay 2: it knows only that one.
    let key = SecretKey::from_bytes(&[7u8; 32]);
    let b = endpoint(m2.clone(), Some(key.clone())).await?;
    let id = b.id();
    accept_forever(&b);

    println!("{:<78} {:<7} {:>6}  detail", "case", "result", "ms");
    show(
        "S1 baseline: B's relay URL is known",
        &dial(all.clone(), addr_of(id, &[&u2]), GIVE_UP).await?,
    );
    show(
        "S2 all three relay URLs of the list, B is on one",
        &dial(all.clone(), addr_of(id, &[&u1, &u2, &u3]), GIVE_UP).await?,
    );
    show(
        "S3 A's own list lacks B's relay, URL given",
        &dial(m1.clone(), addr_of(id, &[&u2]), GIVE_UP).await?,
    );
    show(
        "S4 only B's endpoint id, no address information",
        &dial(all.clone(), addr_of(id, &[]), GIVE_UP).await?,
    );
    show(
        "S5 all URLs of the list, B is on none of them",
        &dial(all.clone(), addr_of(id, &[&u1, &u3]), GIVE_UP).await?,
    );

    // A relay in the list that is down: the server is gone (connection refused).
    let (_md, dead, sd) = run_relay_server().await?;
    drop(sd);
    show(
        "S6 list has a stopped relay (refused) besides B's relay",
        &dial(all.clone(), addr_of(id, &[&dead, &u2]), GIVE_UP).await?,
    );

    // A relay in the list that swallows packets (TEST-NET-1, nothing answers).
    let hole: RelayUrl = "https://192.0.2.1:7842".parse()?;
    show(
        "S7 list has a black-hole relay (no answer) besides B's relay",
        &dial(all.clone(), addr_of(id, &[&hole, &u2]), GIVE_UP).await?,
    );

    // Ten URLs, one of them right.
    let mut servers = Vec::new();
    let mut wrong = Vec::new();
    for _ in 0..9 {
        let (_m, u, s) = run_relay_server().await?;
        wrong.push(u);
        servers.push(s);
    }
    let mut urls: Vec<&RelayUrl> = wrong.iter().collect();
    urls.push(&u2);
    show(
        "S8 ten relay URLs in the list, B is on one",
        &dial(all.clone(), addr_of(id, &urls), GIVE_UP).await?,
    );

    // The presence message names the relay and the direct addresses together: what path does the first
    // connection take when A is given both?
    show(
        "S11 B's full address (relay and direct addresses, as in a presence message)",
        &dial(all.clone(), b.addr(), GIVE_UP).await?,
    );

    // B moves to relay 3 (same key); A still holds the old single URL, or the whole list.
    b.close().await;
    let b2 = endpoint(m3.clone(), Some(key)).await?;
    accept_forever(&b2);
    show(
        "S9a B moved to relay 3, A dials the old single URL (relay 2)",
        &dial(all.clone(), addr_of(id, &[&u2]), GIVE_UP).await?,
    );
    show(
        "S9b B moved to relay 3, A dials every URL of the list",
        &dial(all.clone(), addr_of(id, &[&u1, &u2, &u3]), GIVE_UP).await?,
    );
    b2.close().await;

    // B's list was changed to {relay 2, relay 4}: relay 4 is unknown to A. Which one does B pick as
    // its home relay, and does a list that merely overlaps help? Ten fresh B, short give-up.
    let (mut ok, mut on_known, mut on_unknown) = (0, 0, 0);
    for _ in 0..10 {
        let b = endpoint(merged(&[&m2, &m4]), None).await?;
        accept_forever(&b);
        let home = b.addr().relay_urls().next().cloned();
        match &home {
            Some(h) if *h == u2 => on_known += 1,
            _ => on_unknown += 1,
        }
        let o = dial(
            all.clone(),
            addr_of(b.id(), &[&u1, &u2, &u3]),
            Duration::from_secs(4),
        )
        .await?;
        ok += usize::from(o.ok);
        b.close().await;
    }
    println!(
        "{:<78} {:<7} {:>6}  home relay known to A: {on_known}, unknown to A: {on_unknown}",
        "S10 B's list {relay 2, relay 4} overlaps A's list in relay 2 (10 runs)",
        format!("{ok}/10"),
        ""
    );
    Ok(())
}
