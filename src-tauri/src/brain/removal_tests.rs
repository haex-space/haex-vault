//! Permanent removal (haex-brain T068a): without the confirmation of what is there nothing
//! changes, a confirmed removal leaves a removed marker in place of the content, and only the
//! app's window may ask.

use brain_core::ids::BlobId;
use brain_core::ports::BlobPort;
use haex_crdt::rusqlite::{params, ToSql};
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::utils::config::{AppDirectoriesOverride, AppDirectoryOverrides};

use super::*;
use crate::brain::ports::{Ports, VaultBlobs};
use crate::instances::paths::vault_paths;
use crate::state::ActiveInstanceHandle;
use crate::storage::query::Query;
use crate::sync::test_support::Device;
use crate::vault_gate::VaultGate;

const VAULT: &str = "Wissen";
const COPY: &[u8] = b"Der Inhalt der Quelle.";
const SOURCE: &str = "00000000-0000-4000-8000-000000000001";
const VERSION: &str = "00000000-0000-4000-8000-000000000002";
const EXTRACTION: &str = "00000000-0000-4000-8000-000000000003";
const QUOTE: &str = "00000000-0000-4000-8000-000000000004";

/// An open vault whose one source has a version with a quote and a full copy.
struct Fixture {
    device: Device,
    ports: Ports,
    blobs: VaultBlobs,
    copy: BlobId,
}

async fn fixture() -> Fixture {
    let device = Device::new();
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
