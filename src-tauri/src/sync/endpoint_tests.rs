use std::time::Duration;

use haex_crdt::rusqlite::params;
use tokio::sync::Notify;

use super::*;
use crate::storage::query::{self, Query};
use crate::sync::test_support::Member;

#[path = "endpoint_connections_tests.rs"]
mod connections;
#[path = "endpoint_dial_addresses_tests.rs"]
mod dial_addresses;

/// How long a test waits for an expected event.
const EVENT_LIMIT: Duration = Duration::from_secs(20);

struct Node {
    node: SyncNode,
    applied: Arc<Notify>,
}

async fn start(member: &Member) -> Node {
    let applied = Arc::new(Notify::new());
    let signal = Arc::clone(&applied);
    let node = SyncNode::bind(
        Arc::clone(&member.device.replica),
        member.keys.clone(),
        member.vault,
        NodeConfig {
            relay_mode: RelayMode::Disabled,
            bind_addr: Some((std::net::Ipv4Addr::LOCALHOST, 0).into()),
            session: None,
        },
        Arc::new(move |_tables| signal.notify_one()),
    )
    .await
    .expect("bind");
    Node { node, applied }
}

fn write_thread(member: &Member, id: &str, title: &str) {
    member
        .device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO chat_threads (id, title, created_at, updated_at) VALUES (?1, ?2, 1, 1) \
                 ON CONFLICT(id) DO UPDATE SET title = excluded.title",
                params![id, title],
            )?;
            Ok(())
        })
        .expect("write thread");
}

fn title(member: &Member, id: &str) -> Option<String> {
    query::read(member.device.db(), |r| {
        r.query_row(
            "SELECT title FROM chat_threads WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
    })
    .expect("read title")
}

/// Waits for `applied` until `done` holds, at most [`EVENT_LIMIT`].
async fn wait_for(applied: &Notify, done: impl Fn() -> bool) {
    tokio::time::timeout(EVENT_LIMIT, async {
        while !done() {
            applied.notified().await;
        }
    })
    .await
    .expect("the change arrives in time");
}

fn pair() -> (Member, Member) {
    let main = Member::genesis();
    let linked = Member::join(&main);
    main.add(&linked);
    (main, linked)
}

/// Forwards UDP between a dialer and `target`, keeping every datagram it
/// sees in both directions, like someone reading the network. Returns the
/// address to dial instead of `target` and the record.
async fn sniffing_proxy(
    target: std::net::SocketAddr,
) -> (std::net::SocketAddr, Arc<Mutex<Vec<u8>>>) {
    use tokio::net::UdpSocket;

    let record = Arc::new(Mutex::new(Vec::new()));
    let front = Arc::new(
        UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("bind"),
    );
    let back = Arc::new(
        UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("bind"),
    );
    back.connect(target).await.expect("connect upstream");
    let client = Arc::new(Mutex::new(None));
    let address = front.local_addr().expect("address");

    let (front_in, back_out, seen, from) = (
        Arc::clone(&front),
        Arc::clone(&back),
        Arc::clone(&record),
        Arc::clone(&client),
    );
    tokio::spawn(async move {
        let mut buffer = vec![0u8; 65536];
        while let Ok((n, source)) = front_in.recv_from(&mut buffer).await {
            *from.lock().expect("lock") = Some(source);
            seen.lock().expect("lock").extend_from_slice(&buffer[..n]);
            let _ = back_out.send(&buffer[..n]).await;
        }
    });
    let (front_out, back_in, seen, to) = (front, back, Arc::clone(&record), client);
    tokio::spawn(async move {
        let mut buffer = vec![0u8; 65536];
        while let Ok(n) = back_in.recv(&mut buffer).await {
            seen.lock().expect("lock").extend_from_slice(&buffer[..n]);
            let destination = *to.lock().expect("lock");
            if let Some(destination) = destination {
                let _ = front_out.send_to(&buffer[..n], destination).await;
            }
        }
    });
    (address, record)
}

fn endpoint_id(seed: u8) -> iroh::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

fn relay(url: &str) -> RelayUrl {
    url.parse().expect("a relay URL")
}
