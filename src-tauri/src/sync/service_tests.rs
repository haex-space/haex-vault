use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use tauri::test::{mock_builder, mock_context, noop_assets};

use super::*;
use crate::sync::test_support::Member;

/// A Tauri app on the mock runtime, to emit events into.
fn mock_app() -> AppHandle<tauri::test::MockRuntime> {
    mock_builder()
        .build(mock_context(noop_assets()))
        .expect("mock app")
        .handle()
        .clone()
}

/// Sync deps for `member`, bound to loopback with no relays at all.
fn deps(member: &Member) -> SyncDeps<tauri::test::MockRuntime> {
    member
        .device
        .db()
        .write(|tx| {
            crate::sync::servers::write(
                tx,
                &crate::sync::servers::ServerConfig::only(Vec::new(), Vec::new()),
            )
        })
        .expect("store a no-relay server configuration");
    SyncDeps {
        replica: Arc::clone(&member.device.replica),
        keys: member.keys.clone(),
        vault: member.vault,
        relay_mode: RelayMode::Disabled,
        nostr_relays: Vec::new(),
        bind_addr: Some((Ipv4Addr::LOCALHOST, 0).into()),
        app: mock_app(),
        peers: None,
        files: None,
    }
}

#[tokio::test]
async fn a_closing_gate_before_start_refuses() {
    let gate = VaultGate::with_runtime(tokio::runtime::Handle::current());
    gate.request_close();
    let member = Member::genesis();
    assert!(SyncService::start(&gate, deps(&member)).is_err());
}

#[tokio::test]
async fn a_closing_gate_ends_the_bound_service_within_budget() {
    let member = Member::genesis();
    let gate = VaultGate::with_runtime(tokio::runtime::Handle::current());
    gate.begin_session().expect("session");
    SyncService::start(&gate, deps(&member)).expect("start");

    gate.request_close();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !gate.is_idle() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the service ends once the close starts");
}

/// Spec 013 FR-005 with spec 057: the drain aborts the service when its shutdown outlasts the
/// cooperative window. The context of the channels between extensions holds a `VaultDb`; left
/// attached to the extension host it kept the tracker from emptying, and the close ended stuck.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_aborted_service_lets_go_of_the_channels_between_extensions() {
    use crate::extensions::host::ExtensionHost;
    use crate::vault_gate::DrainOutcome;

    let member = Member::genesis();
    let gate = VaultGate::with_runtime(tokio::runtime::Handle::current());
    gate.begin_session().expect("session");
    let host = Arc::new(ExtensionHost::default());
    let mut deps = deps(&member);
    deps.peers = Some(PeerDeps {
        host: Arc::clone(&host),
        db: member.device.vault_db_on(&gate),
    });
    SyncService::start(&gate, deps).expect("start");
    tokio::time::timeout(Duration::from_secs(5), async {
        while host.peers.session().is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the service attaches the channels");

    // No cooperative window: the service is aborted wherever it is. A service that ends on its own
    // in the same instant drains as well; what must never happen is the close ending stuck.
    let outcome = gate
        .drain_with(Duration::ZERO, Duration::from_secs(2))
        .await;
    assert!(
        matches!(
            outcome,
            DrainOutcome::Drained | DrainOutcome::DrainedAfterAbort
        ),
        "{outcome:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn reconnect_passes_keep_the_least_gap() {
    let mut pace = ReconnectPace::default();
    let start = tokio::time::Instant::now();
    pace.ready().await;
    assert_eq!(
        start.elapsed(),
        Duration::ZERO,
        "the first pass runs at once"
    );
    pace.ready().await;
    assert_eq!(
        start.elapsed(),
        RECONNECT_MIN_GAP,
        "the next waits out the gap"
    );
    tokio::time::sleep(RECONNECT_MIN_GAP * 3).await;
    let later = tokio::time::Instant::now();
    pace.ready().await;
    assert_eq!(
        later.elapsed(),
        Duration::ZERO,
        "after a quiet while it runs at once"
    );
}

/// A peer that ends every session at once wakes reconnect again after each pass: in ten seconds
/// that is six passes, not the hundreds an unpaced loop made.
#[tokio::test(start_paused = true)]
async fn a_peer_ending_every_session_is_dialed_once_per_gap() {
    let wake = Notify::new();
    let mut pace = ReconnectPace::default();
    let start = tokio::time::Instant::now();
    let mut passes = 0;
    wake.notify_one();
    while start.elapsed() < Duration::from_secs(10) {
        wake.notified().await;
        pace.ready().await;
        passes += 1;
        // The session this pass opened ends at once, and the end wakes reconnect.
        wake.notify_one();
    }
    assert_eq!(passes, 6);
}

/// Spec 105: a pull that applied vault preferences wakes the follower, so a server list that
/// arrived by sync reaches the running endpoint and presence.
#[tokio::test]
async fn an_applied_preference_wakes_the_servers_follower_and_other_tables_do_not() {
    use futures::FutureExt;

    let member = Member::genesis();
    let wake = Arc::new(Notify::new());
    let (changed, _keep) = tokio::sync::watch::channel(0u64);
    let sink = applied_event_sink(
        mock_app(),
        Arc::clone(&member.device.replica),
        member.keys.clone(),
        member.vault,
        Arc::new(changed),
        Arc::clone(&wake),
        Arc::new(Notify::new()),
    );

    sink(["notes".to_string()].into_iter().collect());
    assert!(
        wake.notified().now_or_never().is_none(),
        "a table that holds no server list must not wake the follower"
    );

    sink(["preferences".to_string()].into_iter().collect());
    assert!(
        wake.notified().now_or_never().is_some(),
        "an applied preference must wake the follower"
    );
}

/// FR-043: a main device that pulled a second list of its top generation publishes the merged
/// list and raises the commit signal, so its sessions offer it to the others.
#[tokio::test]
async fn an_applied_fork_of_the_device_list_is_merged_and_announced() {
    use crate::storage::query;
    use crate::sync::device_list;

    let a = Member::genesis();
    let (b, _) = a.copy_of();
    a.device.pull_from(&b.device);
    let (f, g) = (Member::join(&a), Member::join(&b));
    a.add(&f);
    b.add(&g);
    a.device.pull_from(&b.device);
    let commits = Arc::new(Notify::new());
    let (changed, _keep) = tokio::sync::watch::channel(0u64);
    let sink = applied_event_sink(
        mock_app(),
        Arc::clone(&a.device.replica),
        a.keys.clone(),
        a.vault,
        Arc::new(changed),
        Arc::new(Notify::new()),
        Arc::clone(&commits),
    );

    sink(["device_lists".to_string()].into_iter().collect());
    tokio::time::timeout(Duration::from_secs(10), commits.notified())
        .await
        .expect("the merge raises the commit signal");

    let listed = query::read(a.device.db(), |r| {
        let valid = device_list::valid_lists(&device_list::load_all(r)?, &a.vault);
        Ok(device_list::effective(&valid).expect("a list").list.clone())
    })
    .expect("read list");
    assert!(listed.device(&f.keys.device_pubkey).is_some());
    assert!(listed.device(&g.keys.device_pubkey).is_some());
}
