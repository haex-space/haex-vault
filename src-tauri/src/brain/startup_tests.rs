//! After the vault opened and after a sync (haex-brain T070): permanent removals are carried out,
//! the full copies of this device are reported and, on opening, upkeep runs. With the vault's own
//! sync between two devices and its change announcements.

use std::time::Duration;

use brain_core::ids::BlobId;
use brain_core::ports::BlobPort;

use super::*;
use crate::brain::test_app::{app, count, until, write, VAULT};
use crate::sync::test_support::Device;

const COPY: &[u8] = b"Der Inhalt der Quelle.";

const EXTRACTION: &str = "INSERT INTO source_extraction
    (id, source_version_id, text_hash, extractor_version, normalizer_version)
    VALUES (?1, 'v1', ?2, 'plain/1', 'norm/1')";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_knowledge_base_is_looked_after_on_opening_and_after_a_sync() {
    let (local, remote) = (Device::new(), Device::new());
    let (first, later) = ("a".repeat(64), "b".repeat(64));
    write(
        &remote,
        &[
            (
                "INSERT INTO source (id, origin_id, locator, kind, type, license_status)
                 VALUES ('s1', 'o1', 'file:a.txt', 'primary', 'text_file', 'unknown')",
                &[],
            ),
            (
                "INSERT INTO source_version (id, source_id, archive_hash, byte_size, retrieved_at,
                                             retrieved_from, acquired_on_device)
                 VALUES ('v1', 's1', ?1, 3, '2026-01-01T00:00:00Z', 'file:a.txt', 'dev')",
                &[&first],
            ),
            (EXTRACTION, &["x1", &first]),
        ],
    );
    local.pull_from(&remote);
    let app = app(&local);
    let blobs = VaultBlobs::new(&vault_paths(&app).expect("paths"), VAULT);
    let copy = blobs.put(COPY).expect("a full copy on this device");
    // The version was removed, on this device or on another one, before the vault opened.
    write(
        &local,
        &[
            // Every full copy has this row; applying a removal reports the file by it.
            (
                "INSERT INTO blob (sha256, size) VALUES (?1, 22)",
                &[copy.as_str()],
            ),
            (
                "INSERT INTO removed_content (id, kind, removed_at, reason)
                 VALUES ('v1', 'source_version', '2026-01-02T00:00:00Z', 'asked')",
                &[],
            ),
            (
                "INSERT INTO removed_content_blob (id, removed_content_id, sha256)
                 VALUES ('rb1', 'v1', ?1)",
                &[copy.as_str()],
            ),
        ],
    );

    // A full copy this device keeps, last reported long ago, and a claim long expired.
    let db = app.state::<AppState>().database().expect("database");
    let device = resolve_vault_device_uuid(&app, &db)
        .await
        .expect("this device")
        .to_string();
    let kept = blobs.put(b"Eine aufbewahrte Quelle.").expect("a kept copy");
    write(
        &local,
        &[
            (
                "INSERT INTO blob (sha256, size) VALUES (?1, 24)",
                &[kept.as_str()],
            ),
            (
                "INSERT INTO blob_location_no_sync
                     (sha256, vault_device_uuid, path_under_brain_folder, present)
                 VALUES (?1, ?2, ?1, 1)",
                &[kept.as_str(), &device],
            ),
            (
                "INSERT INTO expert (id, name, domain_description)
                 VALUES ('00000000-0000-4000-8000-000000000001', 'Physik', 'Pendel')",
                &[],
            ),
            (
                "INSERT INTO wiki (id, expert_id)
                 VALUES ('00000000-0000-4000-8000-000000000002',
                         '00000000-0000-4000-8000-000000000001')",
                &[],
            ),
            (
                "INSERT INTO page (id, origin_id, wiki_id, title, kind)
                 VALUES ('00000000-0000-4000-8000-000000000003',
                         '00000000-0000-4000-8000-000000000003',
                         '00000000-0000-4000-8000-000000000002', 'Pendel', 'concept')",
                &[],
            ),
            (
                "INSERT INTO claim (id, origin_id, page_id, class, type, kind, status,
                     fact_release, frame_independent, recheck, recorded_at, derived)
                 VALUES ('00000000-0000-4000-8000-000000000004',
                         '00000000-0000-4000-8000-000000000004',
                         '00000000-0000-4000-8000-000000000003', 'free_text',
                         'software_behaviour', 'position', 'integrated', 'none', 1, 0,
                         '2000-01-01T00:00:00Z', 0)",
                &[],
            ),
            (
                "INSERT INTO claim_revision (id, claim_id, text, duplicate_key, author_kind,
                     author_ref, reason, at)
                 VALUES ('00000000-0000-4000-8000-000000000005',
                         '00000000-0000-4000-8000-000000000004', 'Das Pendel schwingt.',
                         'das pendel schwingt', 'user', 'user', 'first',
                         '2000-01-01T00:00:00Z')",
                &[],
            ),
        ],
    );
    let reported = || {
        count(
            &local,
            "archive_location_report WHERE present = 1 AND checked_at > '2001'",
        )
    };

    let gone = |id: &BlobId| !blobs.exists(id).expect("look for the file");
    crate::vault_events::start_for_active_instance(&app, &app.state::<AppState>());
    watch_settled(&app, Duration::from_millis(50));
    until("the file and the rows go after opening", || {
        gone(&copy)
            && count(&local, "source_version") == 0
            && count(&local, "source_extraction") == 0
    })
    .await;
    until("the removed copy is reported as gone", || {
        count(&local, "archive_location_report WHERE present = 0") == 1
    })
    .await;
    until("the copy is reported and upkeep marked the claim", || {
        reported() == 1 && count(&local, "claim WHERE recheck = 1") == 1
    })
    .await;
    write(
        &local,
        &[(
            "UPDATE archive_location_report SET checked_at = '2000-01-01T00:00:00Z'",
            &[],
        )],
    );

    // The other device does not know of the removal yet and extracts the version again.
    write(&remote, &[(EXTRACTION, &["x2", &later])]);
    local.pull_from(&remote);
    until("the late row goes after the sync", || {
        count(&local, "source_extraction") == 0
            && count(&local, "removed_content WHERE id = 'x2'") == 1
    })
    .await;
    until("the copy is reported again after the sync", || {
        reported() == 1
    })
    .await;

    // The other device removes the source of the kept copy while this vault is open.
    write(
        &remote,
        &[
            (
                "INSERT INTO blob (sha256, size) VALUES (?1, 24)",
                &[kept.as_str()],
            ),
            (
                "INSERT INTO removed_content (id, kind, removed_at, reason)
                 VALUES ('v2', 'source_version', '2026-01-03T00:00:00Z', 'asked')",
                &[],
            ),
            (
                "INSERT INTO removed_content_blob (id, removed_content_id, sha256)
                 VALUES ('rb2', 'v2', ?1)",
                &[kept.as_str()],
            ),
        ],
    );
    local.pull_from(&remote);
    until(
        "a removal that arrives by sync deletes and reports the copy",
        || gone(&kept) && count(&local, "archive_location_report WHERE present = 0") == 2,
    )
    .await;

    app.state::<AppState>().gate().request_close();
}
