//! Tests for the rows of the model checks (spec 113, data-model.md "Rules"). The table is tracked by
//! haex-crdt and only exists on a vault opened with the production migrations, so the database tests
//! open a real temporary vault.

// Two tests seed rows below the typed write path: a second device, and a check a newer build wrote.
#![allow(clippy::disallowed_methods)]

use haex_crdt::Database;
use uuid::Uuid;

use super::{missing, report, rows, write_row, Check, CheckRow, FailureKind, Status, Versions};
use crate::model_capabilities::{ModelCapabilities, ToolSupport, ToolUse, ToolUseBasis};
use crate::passwords::test_support::open_test_vault;
use crate::storage::models::{self as models_store, IntegrityStatus, ModelRow, SourceKind};
use crate::storage::query::{self, Query};
use crate::sync::row_ids::row_id_sql;

const V1: Versions = Versions {
    suite: 1,
    support: 1,
};

fn row(model: &str, check: Check, status: Status, sha: &str, versions: Versions) -> CheckRow {
    CheckRow {
        model_id: model.to_owned(),
        check,
        status,
        failure_kind: (status == Status::Failed).then_some(FailureKind::NoCall),
        matched_marker: None,
        duration_ms: 1000,
        completion_tokens: Some(10),
        file_sha256: sha.to_owned(),
        versions,
        finished_at: 7,
    }
}

fn passed(model: &str, check: Check) -> CheckRow {
    row(model, check, Status::Passed, "aaa", V1)
}

/// The device the test vault registered for itself.
fn own_device(db: &Database) -> Uuid {
    let id: Option<String> = query::read(db, |r| {
        r.query_row(
            "SELECT vault_device_uuid FROM known_devices \
             WHERE vault_device_uuid != '00000000-0000-0000-0000-000000000000'",
            &[],
            |row| row.get(0),
        )
    })
    .expect("read the device");
    Uuid::parse_str(&id.expect("the own device")).expect("a uuid")
}

/// Another device of the vault.
fn other_device(db: &Database) -> Uuid {
    let other = Uuid::new_v4();
    db.with_connection(|conn| {
        Ok(conn.execute(
            "INSERT INTO known_devices (installation_uuid, vault_device_uuid, alias, first_seen) \
             VALUES (?1, ?2, 'other', 1)",
            [Uuid::new_v4().to_string(), other.to_string()],
        )?)
    })
    .expect("a second device");
    other
}

fn stored(db: &Database, device: Uuid, model: &str) -> Vec<CheckRow> {
    query::read(db, |r| rows(r, device, model)).expect("read rows")
}

#[test]
fn a_row_holds_for_the_same_loaded_file_and_both_versions_only() {
    let r = passed("m", Check::ToolCall);

    assert!(r.holds("aaa", V1));
    assert!(!r.holds("bbb", V1), "another file was loaded");
    assert!(
        !r.holds(
            "aaa",
            Versions {
                suite: 2,
                support: 1
            }
        ),
        "a new suite"
    );
    assert!(
        !r.holds(
            "aaa",
            Versions {
                suite: 1,
                support: 2
            }
        ),
        "a new output support"
    );
}

#[test]
fn the_missing_checks_are_the_ones_without_a_holding_row() {
    let all = Check::ALL.map(|check| passed("m", check));
    assert!(
        missing(&all, &Check::ALL, "aaa", V1).is_empty(),
        "every check holds"
    );

    assert_eq!(
        missing(&[], &Check::ALL, "aaa", V1),
        Check::ALL,
        "nothing stored yet"
    );

    let partly = [
        passed("m", Check::ToolCall),
        passed("m", Check::ThinkingOff),
    ];
    assert_eq!(
        missing(&partly, &Check::ALL, "aaa", V1),
        [Check::ToolRoundTrip, Check::ThinkingOn]
    );
    assert!(
        missing(&partly, &[Check::ToolCall], "aaa", V1).is_empty(),
        "only the checks a build asks count"
    );

    assert_eq!(
        missing(&all, &Check::ALL, "bbb", V1),
        Check::ALL,
        "another loaded file makes every row stale"
    );
}

#[test]
fn a_written_row_reads_back_and_is_replaced_by_its_device_model_and_check() {
    let (_dir, db) = open_test_vault();
    let device = own_device(&db);
    let first = row("m", Check::ToolCall, Status::Failed, "aaa", V1);
    db.write(|tx| write_row(tx, device, &first)).expect("write");
    assert_eq!(stored(&db, device, "m"), vec![first.clone()]);

    let second = CheckRow {
        status: Status::Passed,
        failure_kind: None,
        file_sha256: "bbb".to_owned(),
        ..first
    };
    db.write(|tx| write_row(tx, device, &second))
        .expect("replace");
    assert_eq!(
        stored(&db, device, "m"),
        vec![second],
        "one row per device, model and check"
    );
}

#[test]
fn the_rows_of_another_device_are_never_read_as_this_devices_result() {
    let (_dir, db) = open_test_vault();
    let own = own_device(&db);
    let other = other_device(&db);
    db.write(|tx| {
        write_row(tx, other, &passed("m", Check::ToolCall))?;
        write_row(tx, other, &passed("m", Check::ThinkingOn))?;
        write_row(tx, own, &passed("m", Check::ToolCall))
    })
    .expect("write");

    let mine = stored(&db, own, "m");

    assert_eq!(mine.len(), 1, "the other device's two rows do not count");
    assert_eq!(stored(&db, other, "m").len(), 2);
    assert_eq!(
        missing(&mine, &Check::ALL, "aaa", V1),
        [Check::ToolRoundTrip, Check::ThinkingOff, Check::ThinkingOn],
        "so this device still has checks to run"
    );
}

#[test]
fn a_row_with_a_check_this_build_does_not_know_reads_as_absent() {
    let (_dir, db) = open_test_vault();
    let device = own_device(&db);
    db.write(|tx| write_row(tx, device, &passed("m", Check::ToolCall)))
        .expect("write");
    // A newer build wrote a check this one has no name for; the table does not restrict the name.
    db.with_connection(|conn| {
        Ok(conn.execute(
            concat!(
                "INSERT INTO model_checks \
                   (id, vault_device_uuid, model_id, check_name, verdict, matched_marker, \
                    duration_ms, completion_tokens, file_sha256, suite_version, support_version, \
                    finished_at) VALUES (",
                row_id_sql!("model_checks", "?1, 'm', 'vision'"),
                ", ?1, 'm', 'vision', 'passed', NULL, 1, NULL, 'aaa', 1, 1, 1)"
            ),
            [device.to_string()],
        )?)
    })
    .expect("seed");

    let read = stored(&db, device, "m");

    assert_eq!(read.len(), 1);
    assert_eq!(read[0].check, Check::ToolCall);
}

#[test]
fn the_report_marks_stale_rows_missing_checks_findings_and_derives_the_speed() {
    let rows = [
        row("m", Check::ToolCall, Status::Failed, "aaa", V1),
        // 30 tokens in 3 s on top of the 10 in 1 s above: 40 tokens in 4 s.
        CheckRow {
            completion_tokens: Some(30),
            duration_ms: 3000,
            ..passed("m", Check::ToolRoundTrip)
        },
        // Stale: ran for another file; it counts for neither the finding nor the speed.
        row("m", Check::ThinkingOff, Status::Failed, "old", V1),
    ];

    let report = report("m", &rows, &Check::ALL, "aaa", V1);

    assert!(report.has_finding, "the holding failed row");
    assert_eq!(report.missing, [Check::ThinkingOff, Check::ThinkingOn]);
    assert_eq!(
        report.checks.iter().map(|c| c.stale).collect::<Vec<_>>(),
        [false, false, true]
    );
    assert_eq!(report.tokens_per_second, Some(10.0));
}

#[test]
fn a_stale_failure_and_a_skipped_row_are_no_finding_and_no_data_means_no_speed() {
    let rows = [
        row("m", Check::ToolCall, Status::Failed, "old", V1),
        CheckRow {
            completion_tokens: None,
            duration_ms: 0,
            ..row("m", Check::ThinkingOff, Status::Skipped, "aaa", V1)
        },
    ];

    let report = report("m", &rows, &Check::ALL, "aaa", V1);

    assert!(!report.has_finding);
    assert_eq!(report.tokens_per_second, None);
}

#[test]
fn a_failed_row_leaves_the_capabilities_of_the_model_untouched() {
    // Spec 113 FR-011: a finding never changes what the chat offers the model.
    let (_dir, db) = open_test_vault();
    let device = own_device(&db);
    let capabilities = ModelCapabilities {
        tool_use: Some(ToolUse::new(ToolSupport::Supported, ToolUseBasis::Curated)),
        ..Default::default()
    };
    let model = ModelRow {
        id: "m".to_owned(),
        provider_id: Uuid::new_v4(),
        name: "m".to_owned(),
        context_window: None,
        fetched_at: Some(1),
        tokenizer_repo: None,
        hf_repo: None,
        hf_filename: None,
        hf_revision: None,
        hf_revision_ref: None,
        file_sha256: Some("aaa".to_owned()),
        integrity_status: IntegrityStatus::Unknown,
        source_kind: SourceKind::Catalog,
        capabilities: Some(capabilities.clone()),
    };
    db.write(|tx| models_store::upsert_model(tx, &model).map(|_| ()))
        .expect("seed the model");

    db.write(|tx| {
        write_row(
            tx,
            device,
            &row("m", Check::ToolCall, Status::Failed, "aaa", V1),
        )
    })
    .expect("write a failed row");

    let after = query::read(&db, |r| models_store::get_model(r, "m"))
        .expect("read")
        .expect("model row");
    assert_eq!(after.capabilities, Some(capabilities));
}
