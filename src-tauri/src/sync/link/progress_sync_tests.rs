//! Both devices show the same progress while the snapshot goes over (spec 106 FR-019, SC-007).

use crate::sync::link::applied;
use tokio::io::{duplex, split, AsyncWriteExt};

use super::tests::{link, newcomer, Newcomer, Run};
use super::*;
use crate::sync::change::PAGE_BUDGET;
use crate::sync::handshake::local_schema;
use crate::sync::test_support::{Device, Member};

/// Writes `count` threads of about `bytes` each, so that the snapshot fills several pages.
pub(super) fn write_big_threads(device: &Device, count: usize, bytes: usize) {
    let title = "x".repeat(bytes);
    device
        .db()
        .write(|tx| {
            for index in 0..count {
                tx.execute(
                    "INSERT INTO chat_threads (id, title, created_at, updated_at) \
                     VALUES (?1, ?2, 1, 1)",
                    haex_crdt::rusqlite::params![format!("big-{index}"), title],
                )?;
            }
            Ok(())
        })
        .expect("write threads");
}

/// A main device whose snapshot is several pages, and a new device.
pub(super) fn several_pages() -> (Member, Newcomer) {
    let main = Member::genesis();
    write_big_threads(&main.device, 8, 1_500_000);
    (main, newcomer())
}

async fn linked() -> Run {
    let (main, joiner) = several_pages();
    let code = LinkCode::generate();
    link(
        &main,
        &joiner,
        &code,
        &code,
        Decision::Accept { as_main: false },
        local_schema(),
    )
    .await
}

fn is_monotone(values: &[LinkProgress]) -> bool {
    values.windows(2).all(|w| w[0].done <= w[1].done)
}

#[tokio::test]
async fn the_main_device_reports_what_the_new_device_stored() {
    let run = linked().await;
    run.host.as_ref().expect("linked");
    run.join.as_ref().expect("joined");

    assert!(
        run.join_progress.len() >= 4,
        "the snapshot is several pages: {:?}",
        run.join_progress
    );
    assert_eq!(
        run.host_progress.len(),
        run.join_progress.len(),
        "one report per stored page and no page skipped, however fast they come"
    );
    assert_eq!(
        run.host_progress, run.join_progress,
        "the main device reports exactly what was stored"
    );
    assert!(is_monotone(&run.host_progress));
    let last = run.host_progress.last().expect("reports");
    assert_eq!(last.done, last.total, "ends at the total");
}

/// SC-007: at every moment of one transfer the two devices agree within one page, and the main
/// device is never ahead of the new one.
#[tokio::test]
async fn the_two_devices_never_differ_by_more_than_a_page_and_the_main_one_never_leads() {
    let run = linked().await;
    run.host.as_ref().expect("linked");

    let (mut host, mut join) = (0u64, 0u64);
    for (moment, (is_host, progress)) in run.timeline.iter().enumerate() {
        if *is_host {
            host = progress.done;
        } else {
            join = progress.done;
        }
        assert!(
            host <= join,
            "moment {moment}: the main device shows {host} B, more than the new device's {join} B"
        );
        assert!(
            join - host <= PAGE_BUDGET as u64,
            "moment {moment}: the main device shows {host} B and the new device {join} B, \
             more than a page of {PAGE_BUDGET} B apart"
        );
    }
    assert_eq!(host, join, "at the end both show the same");
}

fn progress(done: u64, total: u64) -> LinkProgress {
    LinkProgress { done, total }
}

/// Feeds `messages` to `read_until_other` as the new device would send them.
async fn read(
    messages: &[LinkMessage],
    plan: LinkProgress,
) -> (Result<LinkMessage, LinkError>, Vec<LinkProgress>) {
    let (near, far) = duplex(1 << 16);
    let (mut recv, _unused) = split(near);
    let (_unused_read, mut send) = split(far);
    for message in messages {
        write_value(&mut send, message, FRAME_LIMIT)
            .await
            .expect("write");
    }
    send.flush().await.expect("flush");
    let mut seen = Vec::new();
    let result =
        applied::read_until_other(&mut recv, plan, [0; 32], |_, progress| seen.push(progress))
            .await;
    (result, seen)
}

#[tokio::test]
async fn the_done_after_the_acknowledgements_is_what_the_reader_returns() {
    let done = LinkMessage::Done { link_id: [3; 32] };
    let (result, seen) = read(
        &[
            LinkMessage::Applied {
                done: 10,
                page_done: false,
            },
            LinkMessage::Applied {
                done: 25,
                page_done: true,
            },
            done.clone(),
        ],
        progress(0, 25),
    )
    .await;

    assert_eq!(result.expect("the Done"), done);
    assert_eq!(seen, [progress(10, 25), progress(25, 25)]);
}

#[tokio::test]
async fn an_abort_between_acknowledgements_is_returned_too() {
    let abort = LinkMessage::Abort {
        reason: AbortReason::Cancelled,
    };
    let (result, seen) = read(
        &[
            LinkMessage::Applied {
                done: 5,
                page_done: false,
            },
            abort.clone(),
        ],
        progress(0, 25),
    )
    .await;

    assert_eq!(result.expect("the Abort"), abort);
    assert_eq!(seen, [progress(5, 25)]);
}

#[tokio::test]
async fn an_acknowledgement_above_the_announced_total_ends_the_link() {
    let (result, seen) = read(
        &[LinkMessage::Applied {
            done: 26,
            page_done: true,
        }],
        progress(0, 25),
    )
    .await;

    assert!(
        matches!(result, Err(LinkError::Protocol(_))),
        "26 of 25 is a protocol error, got {result:?}"
    );
    assert!(seen.is_empty(), "nothing above the total is shown");
}

#[tokio::test]
async fn an_acknowledgement_below_an_earlier_one_ends_the_link() {
    let (result, seen) = read(
        &[
            LinkMessage::Applied {
                done: 20,
                page_done: false,
            },
            LinkMessage::Applied {
                done: 19,
                page_done: true,
            },
        ],
        progress(0, 25),
    )
    .await;

    assert!(
        matches!(result, Err(LinkError::Protocol(_))),
        "19 after 20 is a protocol error, got {result:?}"
    );
    assert_eq!(seen, [progress(20, 25)], "only the first is shown");
}
