//! What a kept copy leaves in its target folder and what it takes from there: nothing the row does not
//! name, no bytes shared with another file, and no folder in the place of a drive that is gone.

use super::*;

/// Changes the schema, which the CRDT write path does not do.
#[allow(clippy::disallowed_methods)]
fn schema(copy: &Fixture, sql: &str) {
    copy.db
        .with_connection(|conn| Ok(conn.execute_batch(sql)?))
        .expect("schema");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_file_the_row_does_not_name_does_not_stay() {
    let (copy, _) = film(Some("v1"));
    schema(
        &copy,
        "CREATE TRIGGER refused BEFORE UPDATE ON haex_files_interrupted_no_sync \
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    );
    copy.closed_at(300_000).await;
    assert!(copy.files().is_empty(), "nothing could find it again");
    schema(&copy, "DROP TRIGGER refused");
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

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_that_cannot_be_noted_does_not_make_its_target_either() {
    let (copy, _) = film(Some("v1"));
    schema(
        &copy,
        "CREATE TRIGGER refused BEFORE INSERT ON haex_files_interrupted_no_sync \
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    );
    let target = copy.target.path();
    std::fs::remove_dir(target).unwrap();
    assert!(matches!(copy.go_on().await.outcome, Outcome::Failed(_)));
    assert!(!target.exists());
    std::fs::create_dir(target).unwrap();
    assert_eq!(copy.go_on().await.outcome, Outcome::Done);
    copy.is_complete();
}

/// Copied from the start without it, the row and its part file would stay behind.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_that_cannot_be_read_ends_the_copy() {
    let (copy, _) = film(Some("v1"));
    copy.closed_at(300_000).await;
    let plan = Plan::of_items(copy.row().expect("a row").items);
    let keep = Keep {
        db: copy.db.clone(),
        device: copy.device,
        id: "copy".to_owned(),
        closing: CancellationToken::new(),
        given_up: CancellationToken::new(),
    };
    schema(&copy, "DROP TABLE haex_files_interrupted_no_sync");
    assert!(Keeper::begin(keep, &copy.job(), &plan).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_chosen_before_the_end_is_still_the_name() {
    let (copy, _) = before_the_name().await;
    let chosen = copy.target.path().join("film (2).mp4");
    copy.change(|file| file.last_step.as_mut().expect("noted").path = chosen);
    let session = copy.go_on().await;
    assert_eq!(session.outcome, Outcome::Done);
    assert_eq!(session.asked, [""; 0]);
    assert_eq!(copy.files(), [("film (2).mp4".to_owned(), body())]);
}

/// A target that ignores case reports the first file under the name of the second.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_earlier_session_wrote_or_left_out_is_still_known() {
    let (fake, _) = source(&body(), Some("v1"), &[]);
    for name in ["Bild", "CON", "bild"] {
        fake.insert(BUCKET, &format!("ordner/{name}"), &body());
    }
    let copy = Fixture::new(fake, "/ordner");
    copy.closed_at(2_400_000).await;
    assert_eq!(copy.row().expect("a row").state.items_done, 2);
    let folder = copy.target.path().join("ordner");
    if !folder.join("bild").exists() {
        std::fs::write(folder.join("bild"), "da").unwrap();
    }

    let session = copy.go_on().await;
    assert_eq!(session.asked, [""; 0], "replacing would lose the first");
    assert!(
        matches!(session.outcome, Outcome::Failed(_)),
        "CON was left out"
    );
    for name in ["Bild", "bild (2)"] {
        assert!(
            std::fs::read(folder.join(name)).unwrap() == body(),
            "{name}"
        );
    }
    assert!(!folder.join("CON").exists());
    assert!(copy.row().is_none());
}
