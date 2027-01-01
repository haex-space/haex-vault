//! Permanent removal (haex-brain T068a): without the confirmation of what is there nothing
//! changes, a confirmed removal leaves a removed marker in place of the content, and only the
//! app's window may ask. A removal reaches the other devices of the vault, also one that was
//! away for longer than delete markers are kept (T135).

use brain_core::ids::BlobId;
use brain_core::ports::BlobPort;
use brain_store::history_removal::apply_pending_removals;
use haex_crdt::rusqlite::{params, ToSql};
use haex_crdt::RetentionPolicy;
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::utils::config::{AppDirectoriesOverride, AppDirectoryOverrides};

use super::*;
use crate::brain::ports::{Ports, SystemClock, VaultBlobs};
use crate::instances::paths::vault_paths;
use crate::state::ActiveInstanceHandle;
use crate::storage::query::Query;
use crate::sync::inbound::Inbox;
use crate::sync::outbound::{serve, Served};
use crate::sync::progress::Vector;
use crate::sync::resync::prune_absent_and_advance;
use crate::sync::test_support::Device;
use crate::vault_gate::VaultGate;

const VAULT: &str = "Wissen";
const COPY: &[u8] = b"Der Inhalt der Quelle.";
const SOURCE: &str = "00000000-0000-4000-8000-000000000001";
const VERSION: &str = "00000000-0000-4000-8000-000000000002";
const EXTRACTION: &str = "00000000-0000-4000-8000-000000000003";
const QUOTE: &str = "00000000-0000-4000-8000-000000000004";
const LATE_QUOTE: &str = "00000000-0000-4000-8000-000000000005";

/// An open vault whose one source has a version with a quote and a full copy.
struct Fixture {
    device: Device,
    ports: Ports,
    blobs: VaultBlobs,
    copy: BlobId,
}

async fn open_ports(device: &Device) -> (Ports, VaultBlobs) {
    let mut context = mock_context(noop_assets());
    context.config_mut().app.app_directories_override =
        Some(AppDirectoriesOverride::Directories(AppDirectoryOverrides {
            local_data: Some(device.dir().to_path_buf()),
            ..Default::default()
        }));
    let app: AppHandle<MockRuntime> = mock_builder()
        .manage(AppState::new(VaultGate::new()))
        .build(context)
        .expect("mock app")
        .handle()
        .clone();
    app.state::<AppState>()
        .install(
            ActiveInstanceHandle {
                name: VAULT.to_owned(),
                database: device.database(),
            },
            || Ok(()),
        )
        .expect("install the test vault");
    let ports = ports::open(&app, &device.vault_db(), VAULT)
        .await
        .expect("ports");
    let blobs = VaultBlobs::new(&vault_paths(&app).expect("paths"), VAULT);
    (ports, blobs)
}

async fn fixture() -> Fixture {
    let device = Device::new();
    let (ports, blobs) = open_ports(&device).await;
    let copy = blobs.put(COPY).expect("a full copy on this device");
    let hash = copy.as_str().to_owned();
    device
        .db()
        .write(|tx| {
            let rows: [(&str, &[&dyn ToSql]); 6] = [
                (
                    "INSERT INTO source (id, origin_id, locator, kind, type, license_status)
                     VALUES (?1, 'o1', 'file:a.txt', 'primary', 'text_file', 'unknown')",
                    &[&SOURCE],
                ),
                (
                    "INSERT INTO source_version (id, source_id, archive_hash, byte_size,
                                                 retrieved_at, retrieved_from, acquired_on_device)
                     VALUES (?1, ?2, ?3, 3, '2026-01-01T00:00:00Z', 'file:a.txt', 'dev')",
                    &[&VERSION, &SOURCE, &hash],
                ),
                (
                    "INSERT INTO source_extraction (id, source_version_id, text_hash,
                                                    extractor_version, normalizer_version)
                     VALUES (?1, ?2, ?3, 'plain/1', 'norm/1')",
                    &[&EXTRACTION, &VERSION, &hash],
                ),
                (
                    "INSERT INTO quote (id, source_extraction_id, text, language, span_start,
                                        span_end, normalized_start, normalized_end, excerpt_text,
                                        excerpt_start, excerpt_end, excerpt_cut, verified_at,
                                        verified_on_device, verifier_version)
                     VALUES (?1, ?2, 'Inhalt', 'de', 4, 10, 4, 10, 'Der Inhalt', 0, 10,
                             'quote_only', '2026-01-01T00:00:00Z', 'dev', 'verify/1')",
                    &[&QUOTE, &EXTRACTION],
                ),
                ("INSERT INTO blob (sha256, size) VALUES (?1, 22)", &[&hash]),
                (
                    "INSERT INTO full_copy (id, source_version_id, original_blob, requested_at,
                                            made_on_device)
                     VALUES ('f1', ?1, ?2, '2026-01-01T00:00:00Z', 'dev')",
                    &[&VERSION, &hash],
                ),
            ];
            for (sql, values) in rows {
                tx.execute(sql, values)?;
            }
            Ok(())
        })
        .expect("write a stored source");
    Fixture {
        device,
        ports,
        blobs,
        copy,
    }
}

fn count(f: &Fixture, table: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {table}");
    crate::storage::query::read(f.device.db(), |r| {
        r.query_row(&sql, params![], |row| row.get(0))
    })
    .expect("count")
    .expect("a count is one row")
}

/// Runs off the async runtime, as the command does: the ports hold a blocking client.
async fn remove(f: Fixture, args: BrainRemoveArgs) -> (Fixture, Result<BrainRemoval>) {
    tokio::task::spawn_blocking(move || {
        let answer = remove_confirmed(&f.device.vault_db(), &f.ports.env(), &args);
        (f, answer)
    })
    .await
    .expect("join")
}

/// The blocking client of the ports must not be dropped on the async runtime.
async fn done(f: Fixture) {
    tokio::task::spawn_blocking(move || drop(f))
        .await
        .expect("join");
}

fn confirmed(reason: &str) -> BrainRemoveArgs {
    BrainRemoveArgs {
        id: VERSION.parse().expect("a uuid"),
        reason: reason.to_owned(),
        quotes: 1,
        full_copy: true,
    }
}

fn untouched(f: &Fixture) {
    assert_eq!(count(f, "removed_content"), 0);
    assert_eq!(count(f, "source_version"), 1);
    assert!(f.blobs.exists(&f.copy).expect("look for the copy"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_confirmed_removal_leaves_a_marker_in_place_of_the_content() {
    let f = fixture().await;
    let listed_before = listed(&f.device.vault_db()).expect("list");
    assert_eq!(
        listed_before,
        vec![RemovableVersion {
            id: VERSION.parse().expect("a uuid"),
            source_id: SOURCE.parse().expect("a uuid"),
            address: "file:a.txt".to_owned(),
            retrieved_at: 1_767_225_600_000,
            revision: None,
            quotes: 1,
            full_copy: true,
        }]
    );

    let (f, answer) = remove(f, confirmed(" Gehört nicht hierher. ")).await;

    assert_eq!(
        answer.expect("remove"),
        BrainRemoval::Removed { files_left: 0 }
    );
    assert_eq!(count(&f, "source_version"), 0);
    assert_eq!(count(&f, "quote"), 0);
    assert_eq!(count(&f, "full_copy"), 0);
    assert_eq!(
        count(
            &f,
            "removed_content WHERE kind = 'source_version' AND reason = 'Gehört nicht hierher.'"
        ),
        1
    );
    assert!(!f.blobs.exists(&f.copy).expect("look for the copy"));
    assert!(listed(&f.device.vault_db()).expect("list").is_empty());

    let (f, again) = remove(f, confirmed("Test")).await;
    assert_eq!(again.expect("answer"), BrainRemoval::Changed);
    done(f).await;
}

/// A second device of the vault that pulled the stored source and holds its own file of the
/// full copy, as a device that made or fetched one does.
async fn second_device(first: &Fixture) -> Fixture {
    let device = Device::new();
    device.pull_from(&first.device);
    let (ports, blobs) = open_ports(&device).await;
    let copy = blobs.put(COPY).expect("the copy on the second device");
    Fixture {
        device,
        ports,
        blobs,
        copy,
    }
}

/// A further quote of the stored version, written on `device`.
fn quote_again(device: &Device) {
    device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO quote (id, source_extraction_id, text, language, span_start,
                                    span_end, normalized_start, normalized_end, excerpt_text,
                                    excerpt_start, excerpt_end, excerpt_cut, verified_at,
                                    verified_on_device, verifier_version)
                 VALUES (?2, ?1, 'Der', 'de', 0, 3, 0, 3, 'Der Inhalt', 0, 10, 'quote_only',
                         '2026-01-02T00:00:00Z', 'dev', 'verify/1')",
                params![EXTRACTION, LATE_QUOTE],
            )?;
            Ok(())
        })
        .expect("quote again");
}

/// What a device does with rows it received: the pass of [`crate::brain::startup`].
async fn apply(f: Fixture) -> Fixture {
    tokio::task::spawn_blocking(move || {
        let env = f.ports.env();
        let report =
            apply_pending_removals(&f.device.vault_db(), env.blobs, env.device, &SystemClock)
                .expect("apply the removals");
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        f
    })
    .await
    .expect("join")
}

/// What a sender answers a device that is too far behind: a snapshot, after whose last page the
/// receiver drops what it did not carry.
fn replace_from(from: &Device, into: &Device) {
    let Served::Pages(mut outbox) = serve(&from.replica, &Vector::new(), true).expect("serve")
    else {
        panic!("a snapshot request is always served");
    };
    let mut inbox = Inbox::for_snapshot();
    while let Some(page) = outbox.next_page() {
        inbox.receive(&into.replica, page).expect("receive page");
    }
    let (kept, served) = inbox.into_snapshot().expect("a finished snapshot");
    prune_absent_and_advance(&into.replica, &kept, &served).expect("prune");
}

/// No row of the content is left on `f`. Asked right after a pull, before [`apply`] could hide
/// a delete the pull failed to bring.
fn rows_gone(f: &Fixture) {
    for table in ["source_version", "source_extraction", "quote", "full_copy"] {
        assert_eq!(count(f, table), 0, "{table}");
    }
}

/// Whether `f` holds the removal marker of `id`, of the kind a reference resolves it by.
fn marked(f: &Fixture, kind: &str, id: &str) -> bool {
    count(
        f,
        &format!("removed_content WHERE id = '{id}' AND kind = '{kind}' AND reason = 'Test'"),
    ) == 1
}

/// The content is gone from `f`, with its file, and a marker stands in its place.
fn gone(f: &Fixture) {
    rows_gone(f);
    assert!(
        marked(f, "source_version", VERSION),
        "references show removed"
    );
    assert!(!f.blobs.exists(&f.copy).expect("look for the copy"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removal_reaches_a_second_device() {
    let first = fixture().await;
    let second = second_device(&first).await;
    let (first, answer) = remove(first, confirmed("Test")).await;
    answer.expect("remove");

    second.device.pull_from(&first.device);
    rows_gone(&second);
    assert!(marked(&second, "source_version", VERSION));
    assert!(
        second
            .blobs
            .exists(&second.copy)
            .expect("look for the copy"),
        "a file is each device's own to delete"
    );
    let second = apply(second).await;

    gone(&second);
    done(first).await;
    done(second).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removal_reaches_a_device_that_missed_the_delete_markers() {
    let first = fixture().await;
    let second = second_device(&first).await;
    // While away it cites the version once more; the first device never hears of this quote.
    quote_again(&second.device);
    let (first, answer) = remove(first, confirmed("Test")).await;
    answer.expect("remove");
    // What maintenance does with markers older than the retention.
    first
        .device
        .db()
        .cleanup_deleted_rows(RetentionPolicy::All, |_, _| Ok(()))
        .expect("prune the delete markers");

    replace_from(&first.device, &second.device);
    for table in ["source_version", "source_extraction", "full_copy"] {
        assert_eq!(count(&second, table), 0, "the snapshot drops {table}");
    }
    assert!(marked(&second, "source_version", VERSION));
    assert!(
        second
            .blobs
            .exists(&second.copy)
            .expect("look for the copy"),
        "the file is still there, named only by the removal"
    );
    assert_eq!(
        count(&second, "quote"),
        1,
        "the snapshot keeps its own quote"
    );

    // The first device pulls the quote before the second one has removed it.
    first.device.pull_from(&second.device);
    assert_eq!(count(&first, "quote"), 1, "the late quote arrives");
    let first = apply(first).await;
    gone(&first);
    assert!(marked(&first, "quote", LATE_QUOTE));

    let second = apply(second).await;
    gone(&second);
    assert!(marked(&second, "quote", LATE_QUOTE));

    // And nothing comes back from the device that was away.
    first.device.pull_from(&second.device);
    gone(&first);
    assert!(marked(&first, "quote", LATE_QUOTE));
    done(first).await;
    done(second).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_the_confirmation_of_what_is_there_nothing_changes() {
    let mut f = fixture().await;
    let stale = [
        BrainRemoveArgs {
            quotes: 0,
            ..confirmed("Test")
        },
        BrainRemoveArgs {
            full_copy: false,
            ..confirmed("Test")
        },
    ];
    for args in stale {
        let (back, answer) = remove(f, args).await;
        f = back;
        assert_eq!(answer.expect("answer"), BrainRemoval::Changed);
        untouched(&f);
    }
    let (f, blank) = remove(f, confirmed("  ")).await;
    assert!(
        matches!(blank, Err(HaexError::InvalidInput { .. })),
        "{blank:?}"
    );
    untouched(&f);
    done(f).await;
}

#[test]
fn only_the_main_window_may_remove() {
    assert!(require_main("main").is_ok());
    for other in ["extension", "agent-browser", ""] {
        assert!(require_main(other).is_err(), "{other}");
    }
}
