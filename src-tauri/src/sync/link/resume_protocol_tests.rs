//! The continue protocol over real connections between two endpoints: the handler is registered on
//! its own ALPN, a broken link is continued through it, and a stranger's repeated attempts are
//! closed before any MAC is computed (spec 106 research R4, R8).

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::RelayMode;

use super::resume_support::{break_link, record_of, several_groups, thread_sizes, Cut};
use super::tests::{pending_of, Newcomer};
use super::*;
use crate::extensions::peers::throttle::ATTEMPTS_PER_ENDPOINT;
use crate::sync::endpoint::{NodeConfig, Protocols, SyncNode};
use crate::sync::link::code::{resume_mac_new, vector_hash, ResumeHello};
use crate::sync::link::host_task::now_ms;
use crate::sync::link::join::Stage;
use crate::sync::link::path_log::LinkTimings;
use crate::sync::link::resume_host::ResumeHost;
use crate::sync::link::resume_join::{self, ResumeJoin};
use crate::sync::link::resume_protocol::{ResumeEvent, ResumeEvents, ResumeProtocol};
use crate::sync::progress::Vector;
use crate::sync::test_support::Member;
use crate::sync::wire::{write_value, HANDSHAKE_FRAME_LIMIT, LINK_RESUME_ALPN};

fn config() -> NodeConfig {
    NodeConfig {
        relay_mode: RelayMode::Disabled,
        bind_addr: Some((std::net::Ipv4Addr::LOCALHOST, 0).into()),
        session: None,
    }
}

/// A main device with the continue handler registered, the host behind it, and what its handler
/// reported.
struct Served {
    node: SyncNode,
    host: Arc<ResumeHost>,
    events: Arc<Mutex<Vec<ResumeEvent>>>,
}

async fn serve(main: &Member) -> Served {
    let host = Arc::new(ResumeHost::new(
        Arc::clone(&main.device.replica),
        main.keys.clone(),
        main.vault,
    ));
    let reported = Arc::new(Mutex::new(Vec::new()));
    let events = Arc::new(ResumeEvents::default());
    {
        let reported = Arc::clone(&reported);
        events.set(Arc::new(move |event| {
            reported.lock().expect("lock").push(event)
        }));
    }
    let (handler_host, handler_events) = (Arc::clone(&host), Arc::clone(&events));
    let protocols = Protocols::default().with(LINK_RESUME_ALPN, move |tasks| {
        ResumeProtocol::new(handler_host, tasks, handler_events)
    });
    let node = SyncNode::bind_with(
        Arc::clone(&main.device.replica),
        main.keys.clone(),
        main.vault,
        config(),
        Arc::new(|_| {}),
        protocols,
    )
    .await
    .expect("bind the main device");
    Served {
        node,
        host,
        events: reported,
    }
}

/// The new device's endpoint, bound with the keys the main device's record names.
async fn dialer(main: &Member, joiner: &Newcomer) -> SyncNode {
    SyncNode::bind_with(
        Arc::clone(&joiner.device.replica),
        joiner.keys.clone(),
        main.vault,
        config(),
        Arc::new(|_| {}),
        Protocols::default(),
    )
    .await
    .expect("bind the new device")
}

#[tokio::test]
async fn a_broken_link_is_continued_over_a_real_connection() {
    let (main, joiner) = several_groups();
    let code = LinkCode::generate();
    break_link(&main, &joiner, &code, Cut::BetweenPages, now_ms()).await;
    let record = record_of(&joiner.device).expect("record");
    let served = serve(&main).await;
    let dialing = dialer(&main, &joiner).await;

    let connection = dialing
        .dial_alpn(served.node.addr(), LINK_RESUME_ALPN)
        .await
        .expect("dial the continue protocol");
    let (mut send, mut recv) = connection.open_bi().await.expect("open a stream");
    let joining = ResumeJoin {
        replica: &joiner.device.replica,
        keys: &joiner.keys,
        record: &record,
        now_ms: now_ms(),
    };
    let seen = Mutex::new(Vec::new());
    let joined = resume_join::run(
        &mut send,
        &mut recv,
        main.keys.endpoint_id,
        &joining,
        |stage| {
            if let Stage::Transferring { progress } = stage {
                seen.lock().expect("lock").push(progress);
            }
        },
        &mut LinkTimings::default(),
    )
    .await
    .expect("the link continues");

    assert!(!joined.as_main);
    assert_eq!(thread_sizes(&joiner.device), thread_sizes(&main.device));
    // As the first exchange ends: the new device waits for the main device to close, so its `Done`
    // is not lost to its own close.
    tokio::time::timeout(Duration::from_secs(10), connection.closed())
        .await
        .expect("the main device closes the connection");
    // The main device reports the end once it has published the list.
    let reported = async {
        loop {
            if served
                .events
                .lock()
                .expect("lock")
                .iter()
                .any(|event| matches!(event, ResumeEvent::Linked(_)))
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), reported)
        .await
        .expect("the main device reports the linked device");
    assert!(pending_of(&main.device).is_empty());
    let progress = seen.into_inner().expect("lock");
    assert_eq!(progress.last().map(|p| p.done == p.total), Some(true));
}

/// A stranger that keeps trying costs the main device a counter, not a MAC: after the attempts
/// the throttle allows in a window, the connections are closed before the hello is read.
#[tokio::test]
async fn a_strangers_repeated_attempts_are_closed_before_any_mac_work() {
    let (main, joiner) = several_groups();
    let code = LinkCode::generate();
    break_link(&main, &joiner, &code, Cut::BeforeTheFirstPage, now_ms()).await;
    let pending = pending_of(&main.device).remove(0);
    let served = serve(&main).await;
    let dialing = dialer(&main, &joiner).await;
    let attempts = ATTEMPTS_PER_ENDPOINT as usize + 3;

    for attempt in 0..attempts {
        let connection = dialing
            .dial_alpn(served.node.addr(), LINK_RESUME_ALPN)
            .await
            .expect("dial");
        let (mut send, _recv) = connection.open_bi().await.expect("open a stream");
        // A hello that is well formed and carries a wrong proof: it costs a MAC if it is read.
        let hello = LinkMessage::ResumeHello {
            link_id: pending.link_id,
            nonce_n: [attempt as u8; 32],
            vector: Vector::new(),
            mac_n: resume_mac_new(
                &[0xEE; 32],
                &ResumeHello {
                    link_id: pending.link_id,
                    nonce_n: [attempt as u8; 32],
                    endpoint_n: joiner.keys.endpoint_id,
                    endpoint_h: main.keys.endpoint_id,
                    vector_hash: vector_hash(&Vector::new()),
                },
            ),
        };
        write_value(&mut send, &hello, HANDSHAKE_FRAME_LIMIT)
            .await
            .expect("write the hello");
        // Closed either way: wait for it.
        tokio::time::timeout(Duration::from_secs(10), connection.closed())
            .await
            .expect("the main device closes the connection");
    }

    let checked = served.host.macs_checked.load(Ordering::SeqCst);
    assert_eq!(
        checked, ATTEMPTS_PER_ENDPOINT as usize,
        "{attempts} attempts, but only the first {ATTEMPTS_PER_ENDPOINT} may cost a MAC"
    );
}
