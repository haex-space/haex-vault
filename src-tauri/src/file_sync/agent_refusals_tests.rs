//! Agent actions that are refused or only read, without or before any question to the user.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn without_the_permission_every_action_is_refused() {
    let scene = Scene::new();
    let id = scene.stored("/home/a", "/home/b").await;
    for on in [None, Some(false)] {
        if let Some(on) = on {
            scene.permit(on);
        }
        for (action, input) in [
            ("syncRules.list", json!({})),
            ("syncRules.status", json!({ "id": id })),
            ("syncRules.create", json_of(&draft("/home/c", "/home/d"))),
            (
                "syncRules.update",
                json!({ "id": id, "draft": json_of(&draft("/home/a", "/home/z")) }),
            ),
            ("syncRules.delete", json!({ "id": id })),
        ] {
            let refused = scene.run(action, input).await.expect_err(action);
            assert_eq!(refused.code, "sync_rules_not_granted", "{action}");
            assert!(
                refused.message.contains("Sync-Regeln verwalten"),
                "names the permission (scenario 1)"
            );
        }
    }
    assert!(scene.asked().is_empty());
    assert_eq!(scene.rules().await, ["Fotos"], "nothing changed");
}

#[tokio::test(flavor = "multi_thread")]
async fn rules_and_their_status_are_read_without_a_question() {
    let scene = Scene::new();
    let id = scene.stored("/home/a", "/home/b").await;
    scene.permit(true);
    let list = scene.run("syncRules.list", json!({})).await.expect("list");
    assert_eq!(list[0]["rule"]["id"], id.as_str());
    assert_eq!(list[0]["status"]["state"], "active", "scenario 2");
    let one = scene
        .run("syncRules.status", json!({ "id": id }))
        .await
        .expect("status");
    assert_eq!(one["rule"]["source"]["path"], "/home/a");
    let missing = scene
        .run("syncRules.status", json!({ "id": "nope" }))
        .await
        .expect_err("unknown");
    assert_eq!(missing.code, "sync_rules_not_found");
    assert!(scene.asked().is_empty(), "no question for reading");
}

#[tokio::test(flavor = "multi_thread")]
async fn haexs_own_places_and_contacts_shares_are_refused_before_asking() {
    let scene = Scene::new();
    scene.permit(true);
    let own = draft(&format!("{OWN}/vaults"), "/home/b");
    let share = SyncRuleDraft {
        target: SyncRulePlace {
            location: SourceRef::Storage {
                storage_id: "share:abc".to_owned(),
            },
            path: "/".to_owned(),
        },
        ..draft("/home/a", "/home/b")
    };
    for wanted in [own, share] {
        let refused = scene
            .run("syncRules.create", json_of(&wanted))
            .await
            .expect_err("scenario 5");
        assert_eq!(refused.code, "sync_rules_invalid_place");
    }
    let id = scene.stored("/home/a", "/home/b").await;
    let refused = scene
        .run(
            "syncRules.update",
            json!({ "id": id, "draft": json_of(&draft(OWN, "/home/b")) }),
        )
        .await
        .expect_err("own place");
    assert_eq!(refused.code, "sync_rules_invalid_place");
    assert!(scene.asked().is_empty(), "refused before asking");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_that_cannot_be_stored_is_refused_before_asking() {
    let scene = Scene::new();
    scene.permit(true);
    scene.stored("/home/a", "/home/b").await;
    let refused = scene
        .run(
            "syncRules.create",
            json_of(&draft("/home/a/sub", "/home/c")),
        )
        .await
        .expect_err("overlap");
    assert_eq!(refused.code, "sync_rules_overlap");
    let bad = scene
        .run("syncRules.create", json!({ "name": "x" }))
        .await
        .expect_err("not a rule");
    assert_eq!(bad.code, "invalid_input");
    assert!(scene.asked().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_with_the_old_place_names_is_refused_and_changes_nothing() {
    // Spec 075 FR-006: no alias for the names before source and target. The draft is complete, so
    // the missing `source` and `target` refuse the call before anything is asked or stored.
    let scene = Scene::new();
    scene.permit(true);
    let mut old = json_of(&draft("/home/a", "/home/b"));
    let fields = old.as_object_mut().expect("a draft is an object");
    let (first, second) = (fields.remove("source"), fields.remove("target"));
    fields.insert("placeA".to_owned(), first.expect("source"));
    fields.insert("placeB".to_owned(), second.expect("target"));
    fields.insert("direction".to_owned(), json!("aToB"));

    let refused = scene
        .run("syncRules.create", old.clone())
        .await
        .expect_err("old names");
    assert_eq!(refused.code, "invalid_input");
    let id = scene.stored("/home/a", "/home/b").await;
    let refused = scene
        .run("syncRules.update", json!({ "id": id, "draft": old }))
        .await
        .expect_err("old names");
    assert_eq!(refused.code, "invalid_input");
    assert!(scene.asked().is_empty(), "nobody was asked");
    assert_eq!(
        scene.rules().await,
        ["Fotos"],
        "only the stored rule exists"
    );
}
