//! What another device wrote is found here after a sync, and what this device already had is found
//! after opening (spec 133, FR-008).

use std::time::Duration;

use super::*;
use crate::brain::test_app::{app, count, until, write};
use crate::sync::test_support::Device;

const PAGE: &str = "00000000-0000-4000-8000-000000000003";

/// The page "Pendel" with a first text.
fn first_text(device: &Device) {
    write(
        device,
        &[
            (
                "INSERT INTO expert (id, name, domain_description)
                 VALUES ('00000000-0000-4000-8000-000000000001', 'Physik', '')",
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
                 VALUES (?1, ?1, '00000000-0000-4000-8000-000000000002', 'Pendel', 'concept')",
                &[PAGE],
            ),
            (
                "INSERT INTO page_version (id, page_id, text, size, author_kind, author_ref,
                                           reason, at)
                 VALUES ('00000000-0000-4000-8000-000000000006', ?1, 'Messing', 7, 'user', 'user',
                         'first', '2026-01-01T00:00:00Z')",
                &[PAGE],
            ),
        ],
    );
}

fn claim(device: &Device) {
    write(
        device,
        &[
            (
                "INSERT INTO claim (id, origin_id, page_id, class, type, kind, status,
                     fact_release, frame_independent, recheck, recorded_at, derived)
                 VALUES ('00000000-0000-4000-8000-000000000004',
                         '00000000-0000-4000-8000-000000000004', ?1, 'free_text',
                         'software_behaviour', 'position', 'integrated', 'none', 1, 0,
                         '2026-01-01T00:00:00Z', 0)",
                &[PAGE],
            ),
            (
                "INSERT INTO claim_revision (id, claim_id, text, duplicate_key, author_kind,
                     author_ref, reason, at)
                 VALUES ('00000000-0000-4000-8000-000000000005',
                         '00000000-0000-4000-8000-000000000004', 'Das Pendel schwingt.',
                         'das pendel schwingt', 'user', 'user', 'first',
                         '2026-01-01T00:00:00Z')",
                &[],
            ),
        ],
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn texts_and_claims_of_another_device_are_found_after_a_sync() {
    let (local, remote) = (Device::new(), Device::new());
    first_text(&remote);
    local.pull_from(&remote);
    let app = app(&local);
    let texts = || count(&local, "page_fts_no_sync WHERE text MATCH 'Messing'");
    let claims = || count(&local, "claim_fts_no_sync WHERE text MATCH 'schwingt'");
    assert_eq!(texts(), 0, "a sync alone does not fill the index");

    crate::vault_events::start_for_active_instance(&app, &app.state::<AppState>());
    watch_settled(&app, Duration::from_millis(50));
    until("the text is found after opening", || texts() == 1).await;
    assert_eq!(claims(), 0);

    claim(&remote);
    local.pull_from(&remote);
    until("the claim is found after the sync", || claims() == 1).await;
    assert_eq!(texts(), 1, "a rebuild repeats nothing");
}
