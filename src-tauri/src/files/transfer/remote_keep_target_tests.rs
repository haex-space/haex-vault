//! What a kept copy leaves in its target folder and what it takes from there: nothing the row does not
//! name, no bytes shared with another file, and no folder in the place of a drive that is gone.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_part_file_the_row_does_not_name_does_not_stay() {
    let (copy, _) = film(Some("v1"));
    // A trigger is schema, which the CRDT write path does not create.
    #[allow(clippy::disallowed_methods)]
    let schema = |sql: &str| {
        copy.db
            .with_connection(|conn| Ok(conn.execute_batch(sql)?))
            .expect("schema");
    };
    schema(
        "CREATE TRIGGER refused BEFORE UPDATE ON haex_files_interrupted_no_sync \
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    );
    copy.closed_at(300_000).await;
    assert!(copy.files().is_empty(), "nothing could find it again");
    schema("DROP TRIGGER refused");
    assert_eq!(copy.go_on().await.outcome, Outcome::Done);
    copy.is_complete();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_complete_part_file_with_a_second_name_is_read_again() {
    let (copy, paths) = before_the_name().await;
    let elsewhere = tempfile::tempdir().unwrap();
    let second = elsewhere.path().join("sicherung");
    std::fs::hard_link(&paths.part, &second).unwrap();
    *copy.fake.versions.lock().unwrap() = None;
    assert_eq!(copy.go_on().await.outcome, Outcome::Done);
    std::fs::write(&second, "anderes").unwrap();
    copy.is_complete();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_target_that_goes_away_is_not_made_anew() {
    for begun in [true, false] {
        let (copy, _) = film(Some("v1"));
        copy.closed_at(300_000).await;
        if !begun {
            // Closed before the file began.
            std::fs::remove_file(copy.state().part).unwrap();
            let state = State::default();
            copy.db
                .write_blocking(|tx| interrupted::save(tx, "copy", &state, 1))
                .expect("save");
        }
        let before = copy.row().expect("a row").state;
        let target = copy.target.path();
        let unplugged = target.with_extension("abgezogen");
        std::fs::rename(target, &unplugged).unwrap();
        match copy.go_on().await.outcome {
            Outcome::Failed(error) => assert_eq!(error.code, FilesErrorCode::NotFound),
            other => panic!("{begun}: {other:?}"),
        }
        assert!(!target.exists(), "{begun}");
        assert_eq!(copy.row().expect("it stays listed").state, before);

        std::fs::rename(&unplugged, target).unwrap();
        assert_eq!(copy.go_on().await.outcome, Outcome::Done);
        copy.is_complete();
    }
}

#[test]
fn only_folders_below_the_target_are_made() {
    let folder = tempfile::tempdir().unwrap();
    let target = folder.path().join("stick");
    let below = target.join("a/b");
    let gone = make_below(&target, &below).unwrap_err();
    assert_eq!(gone.kind(), ErrorKind::NotFound);
    std::fs::create_dir(&target).unwrap();
    make_below(&target, &below).expect("made");
    make_below(&target, &below).expect("there already");
    std::fs::write(target.join("datei"), "").unwrap();
    assert!(make_below(&target, &target.join("datei")).is_err());
}
