//! Shared harness of the continue tests (spec 106): a first exchange that is cut at a chosen
//! moment, so that both devices are left as a break leaves them, and a continuation on a new
//! stream over the same two vaults.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use tokio::io::{duplex, split, AsyncWrite};

use super::tests::Newcomer;
use super::*;
use crate::storage::query::{self, Query};
use crate::sync::endpoint::{NodeConfig, Protocols, SyncNode};
use crate::sync::handshake::local_schema;
use crate::sync::link::join::{self, Join, Joined};
use crate::sync::link::path_log::LinkTimings;
use crate::sync::link::resume_host::{ResumeHost, ResumeProgress, Resumed};
use crate::sync::link::resume_join::{self, ResumeJoin};
use crate::sync::link::resume_protocol::{ResumeEvent, ResumeEvents, ResumeProtocol};
use crate::sync::link::resume_record::{self, ResumeRecord};
use crate::sync::link::status::LinkProgress;
use crate::sync::replica::Replica;
use crate::sync::test_support::{Device, Member};
use crate::sync::wire::LINK_RESUME_ALPN;
use iroh::RelayMode;

/// Writes `count` threads of about `bytes` each, every one in a transaction of its own: a group is
/// stored whole or not at all, so only several groups leave partial progress to continue from.
pub(in crate::sync::link) fn write_threads(
    device: &Device,
    prefix: &str,
    count: usize,
    bytes: usize,
) {
    let title = "x".repeat(bytes);
    for index in 0..count {
        device
            .db()
            .write(|tx| {
                tx.execute(
                    "INSERT INTO chat_threads (id, title, created_at, updated_at) \
                     VALUES (?1, ?2, 1, 1)",
                    haex_crdt::rusqlite::params![format!("{prefix}-{index}"), title],
                )?;
                Ok(())
            })
            .expect("write a thread");
    }
}

/// A main device whose snapshot is several pages made of several groups, and a new device.
pub(in crate::sync::link) fn several_groups() -> (Member, Newcomer) {
    let main = Member::genesis();
    write_threads(&main.device, "big", 8, 1_500_000);
    (main, super::tests::newcomer())
}

/// When the first exchange is cut.
#[derive(Debug, Clone, Copy)]
pub(in crate::sync::link) enum Cut {
    /// Right after the plan: not one page was sent.
    BeforeTheFirstPage,
    /// After about a third of the bytes were confirmed, between two pages.
    BetweenPages,
    /// After the last page was confirmed, before the `Transfer`.
    AfterTheLastPage,
}

impl Cut {
    fn reached(self, progress: LinkProgress) -> bool {
        match self {
            Cut::BeforeTheFirstPage => progress.done == 0,
            Cut::BetweenPages => progress.total > 0 && progress.done * 3 >= progress.total,
            Cut::AfterTheLastPage => progress.total > 0 && progress.done == progress.total,
        }
    }
}

/// A writer that fails once `cut` is set, as a connection that is gone would.
struct Cutting<W> {
    inner: W,
    cut: Arc<AtomicBool>,
}

impl<W: AsyncWrite + Unpin> AsyncWrite for Cutting<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        if self.cut.load(Ordering::SeqCst) {
            return Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
        }
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// What the first exchange left behind.
pub(in crate::sync::link) struct Broken {
    pub(in crate::sync::link) host: Result<Outcome, LinkError>,
    pub(in crate::sync::link) join: Result<Joined, LinkError>,
    /// The pages' bytes the main device had confirmed when the link broke.
    pub(in crate::sync::link) sent: u64,
}

/// Runs the first exchange between `main` and `joiner` and cuts it at `cut`.
pub(in crate::sync::link) async fn break_link(
    main: &Member,
    joiner: &Newcomer,
    code: &LinkCode,
    cut: Cut,
    now_ms: u64,
) -> Broken {
    let (host_side, join_side) = duplex(1 << 22);
    let (host_recv, host_send) = split(host_side);
    let (mut join_recv, mut join_send) = split(join_side);
    let flag = Arc::new(AtomicBool::new(false));
    let sent = Arc::new(Mutex::new(0u64));
    let host = Host {
        replica: &main.device.replica,
        keys: &main.keys,
        vault: main.vault,
        code,
        schema: local_schema(),
        now_ms,
    };
    let joining = Join {
        replica: &joiner.device.replica,
        keys: &joiner.keys,
        vault_device_uuid: joiner.device.db().device_id(),
        code,
        name: "new laptop",
        schema: local_schema(),
        now_ms,
        host_addr: &[],
    };
    let host_side = async {
        let mut send = Cutting {
            inner: host_send,
            cut: Arc::clone(&flag),
        };
        let mut recv = host_recv;
        let cancel = tokio_util::sync::CancellationToken::new();
        run(
            &mut send,
            &mut recv,
            joiner.keys.endpoint_id,
            &host,
            |_| {},
            async { Decision::Accept { as_main: false } },
            |_, progress| {
                *sent.lock().expect("lock") = progress.done;
                if cut.reached(progress) {
                    flag.store(true, Ordering::SeqCst);
                }
            },
            &mut LinkTimings::default(),
            &cancel,
        )
        .await
    };
    let (host_result, join_result) = tokio::join!(host_side, async {
        join::run(
            &mut join_send,
            &mut join_recv,
            main.keys.endpoint_id,
            &joining,
            |_| {},
            |_| Ok(()),
            &mut LinkTimings::default(),
        )
        .await
    });
    let sent = *sent.lock().expect("lock");
    Broken {
        host: host_result,
        join: join_result,
        sent,
    }
}

/// A continuation over a new stream.
pub(in crate::sync::link) struct Continued {
    pub(in crate::sync::link) host: Result<Resumed, LinkError>,
    pub(in crate::sync::link) join: Result<Joined, LinkError>,
    /// What both sides reported, in the order it happened, `true` for the main device's.
    pub(in crate::sync::link) timeline: Vec<(bool, LinkProgress)>,
    pub(in crate::sync::link) host_timings: LinkTimings,
}

/// What each thread holds, by id and the size of its title, so a thread that exists with part of
/// its content is told from a complete one.
pub(in crate::sync::link) fn thread_sizes(device: &Device) -> Vec<(String, i64)> {
    query::read(device.db(), |r| {
        r.query_map(
            "SELECT id, length(title) FROM chat_threads ORDER BY id",
            &[],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    })
    .expect("read threads")
}

/// The record of the new device, as the break left it.
pub(in crate::sync::link) fn record_of(device: &Device) -> Option<ResumeRecord> {
    query::read(device.db(), |r| resume_record::load(r)).expect("read the record")
}

/// A main device that serves continuations from `main`'s vault.
pub(in crate::sync::link) fn resume_host(main: &Member) -> ResumeHost {
    ResumeHost::new(
        Arc::clone(&main.device.replica),
        main.keys.clone(),
        main.vault,
    )
}

/// Continues the link `record` names, `now_ms` after the epoch.
pub(in crate::sync::link) async fn continue_link(
    main: &Member,
    joiner: &Newcomer,
    record: &ResumeRecord,
    now_ms: u64,
) -> Continued {
    let (host_side, join_side) = duplex(1 << 22);
    let (mut host_recv, mut host_send) = split(host_side);
    let (mut join_recv, mut join_send) = split(join_side);
    let timeline = Mutex::new(Vec::new());
    let mut host_timings = LinkTimings::default();
    let serving = resume_host(main);
    let host_result = async {
        let result = serving
            .serve(
                &mut host_send,
                &mut host_recv,
                joiner.keys.endpoint_id,
                now_ms,
                |ResumeProgress { progress, .. }| {
                    timeline.lock().expect("lock").push((true, progress));
                },
                &mut host_timings,
            )
            .await;
        drop((host_send, host_recv));
        result
    };
    let joining = ResumeJoin {
        replica: &joiner.device.replica,
        keys: &joiner.keys,
        record,
        now_ms,
        reached_proof: &std::sync::atomic::AtomicBool::new(false),
    };
    let (host_result, join_result) = tokio::join!(host_result, async {
        resume_join::run(
            &mut join_send,
            &mut join_recv,
            main.keys.endpoint_id,
            &joining,
            |stage| {
                if let join::Stage::Transferring { progress } = stage {
                    timeline.lock().expect("lock").push((false, progress));
                }
            },
            &mut LinkTimings::default(),
        )
        .await
    });
    Continued {
        host: host_result,
        join: join_result,
        timeline: timeline.into_inner().expect("lock"),
        host_timings,
    }
}

/// The replica and the keys of a new device, for code that runs without the harness' types.
pub(in crate::sync::link) fn joiner_parts(
    joiner: &Newcomer,
) -> (Arc<Replica>, crate::sync::keys::DeviceKeys) {
    (Arc::clone(&joiner.device.replica), joiner.keys.clone())
}

// --- Real endpoints ---

pub(in crate::sync::link) fn config() -> NodeConfig {
    NodeConfig {
        relay_mode: RelayMode::Disabled,
        bind_addr: Some((std::net::Ipv4Addr::LOCALHOST, 0).into()),
        session: None,
    }
}

/// A main device with the continue handler registered, the host behind it, and what its handler
/// reported.
pub(in crate::sync::link) struct Served {
    pub(in crate::sync::link) node: SyncNode,
    pub(in crate::sync::link) host: Arc<ResumeHost>,
    pub(in crate::sync::link) events: Arc<Mutex<Vec<ResumeEvent>>>,
}

pub(in crate::sync::link) async fn serve(main: &Member) -> Served {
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
pub(in crate::sync::link) async fn dialer(main: &Member, joiner: &Newcomer) -> SyncNode {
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

/// A link of the harness' vault that broke off between two pages, whose record names `host_addr`
/// (the main device's address, for the new device to dial).
pub(in crate::sync::link) async fn broken_at(
    main: &Member,
    joiner: &Newcomer,
    host_addr: Vec<u8>,
) -> ResumeRecord {
    let code = LinkCode::generate();
    break_link(
        main,
        joiner,
        &code,
        Cut::BetweenPages,
        crate::sync::link::host_task::now_ms(),
    )
    .await;
    let mut record = record_of(&joiner.device).expect("record");
    record.host_addr = host_addr;
    joiner
        .device
        .db()
        .write(|tx| resume_record::store(tx, &record))
        .expect("store the address");
    record
}

/// The resume record of a new device.
pub(in crate::sync::link) fn joiner_record(joiner: &Newcomer) -> Option<ResumeRecord> {
    record_of(&joiner.device)
}

/// What each thread of a new device holds.
pub(in crate::sync::link) fn joiner_sizes(joiner: &Newcomer) -> Vec<(String, i64)> {
    thread_sizes(&joiner.device)
}

/// The new device as the link vault the running app would hold, named `name`; its markers lie
/// beside a file name in the device's directory.
pub(in crate::sync::link) fn joiner_vault(
    joiner: &Newcomer,
    name: &str,
) -> crate::instances::link_vault::LinkVault {
    crate::instances::link_vault::LinkVault::from_parts(
        name,
        joiner.device.database(),
        joiner.keys.clone(),
        joiner.device.dir().join("vault.db"),
    )
}

/// The directory of a new device's vault file.
pub(in crate::sync::link) fn joiner_dir(joiner: &Newcomer) -> std::path::PathBuf {
    joiner.device.dir().to_path_buf()
}
