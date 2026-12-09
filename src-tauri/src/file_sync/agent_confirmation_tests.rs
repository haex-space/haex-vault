//! Rule changes created, updated or removed by an agent wait for the user's confirmation.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_comes_into_being_only_after_the_user_confirms_it() {
    let scene = Scene::new();
    scene.permit(true);
    let mut wanted = draft("/home/a", "/home/b");
    wanted.direction = SyncRuleDirection::Both;
    wanted.delete_mode = SyncRuleDeleteMode::Mirror;
    wanted.interval_secs = 3600;

    scene.answer(false);
    let refused = scene
        .run("syncRules.create", json_of(&wanted))
        .await
        .expect_err("declined");
    assert_eq!(refused.code, "denied_by_user");
    assert!(scene.rules().await.is_empty());
    assert!(scene.session().is_empty(), "the session heard nothing");

    scene.answer(true);
    let created = scene
        .run("syncRules.create", json_of(&wanted))
        .await
        .expect("confirmed (scenario 3)");
    assert_eq!(created["rule"]["direction"], "both");
    assert_eq!(scene.rules().await, ["Fotos"]);
    assert_eq!(scene.session(), ["reload:-"], "the new rule starts");

    let asked = scene.asked();
    assert_eq!(asked.len(), 2, "asked each time");
    let request = &asked[1];
    assert_eq!(request.action, SyncRuleConfirmAction::Create);
    assert_eq!(request.agent_id, crate::files::permissions::BUILTIN_AGENT);
    assert_eq!(request.rule.source.path, "/home/a");
    assert_eq!(request.rule.target.path, "/home/b");
    assert_eq!(request.rule.direction, SyncRuleDirection::Both);
    assert_eq!(request.rule.delete_mode, SyncRuleDeleteMode::Mirror);
    assert_eq!(request.rule.interval_secs, 3600);
    assert!(request.before.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_shows_the_old_values_and_waits_for_the_user() {
    let scene = Scene::new();
    let id = scene.stored("/home/a", "/home/b").await;
    scene.permit(true);
    let mut changed = draft("/home/a", "/home/b");
    changed.delete_mode = SyncRuleDeleteMode::Mirror;
    let input = json!({ "id": id, "draft": json_of(&changed) });

    scene.answer(false);
    scene
        .run("syncRules.update", input.clone())
        .await
        .expect_err("declined");
    let kept = commands::list(&scene.db, DEVICE, None).await.expect("list");
    assert_eq!(kept[0].rule.delete_mode, SyncRuleDeleteMode::Keep);
    assert!(scene.session().is_empty(), "no run was stopped");

    scene.answer(true);
    let updated = scene
        .run("syncRules.update", input)
        .await
        .expect("confirmed");
    assert_eq!(updated["rule"]["deleteMode"], "mirror");
    assert_eq!(
        scene.session(),
        [format!("stop:{id}"), format!("reload:{id}")]
    );

    let request = &scene.asked()[1];
    assert_eq!(request.action, SyncRuleConfirmAction::Update);
    assert_eq!(request.rule.delete_mode, SyncRuleDeleteMode::Mirror);
    let before = request.before.as_ref().expect("the old values");
    assert_eq!(before.delete_mode, SyncRuleDeleteMode::Keep);
    assert_eq!(before.source.path, "/home/a");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_goes_only_after_the_user_confirms() {
    let scene = Scene::new();
    let id = scene.stored("/home/a", "/home/b").await;
    scene.permit(true);

    scene.answer(false);
    scene
        .run("syncRules.delete", json!({ "id": id }))
        .await
        .expect_err("declined");
    assert_eq!(scene.rules().await, ["Fotos"]);

    scene.answer(true);
    scene
        .run("syncRules.delete", json!({ "id": id }))
        .await
        .expect("confirmed");
    assert!(scene.rules().await.is_empty());
    let request = &scene.asked()[1];
    assert_eq!(request.action, SyncRuleConfirmAction::Delete);
    assert_eq!(request.rule.name, "Fotos");
    assert_eq!(request.rule.target.path, "/home/b");
}

#[tokio::test(flavor = "multi_thread")]
async fn every_change_asks_whatever_the_approval_mode() {
    let scene = Scene::new();
    scene.permit(true);
    for (index, mode) in [PermissionMode::Manual, PermissionMode::Auto]
        .into_iter()
        .enumerate()
    {
        let mut wanted = draft(&format!("/home/a{index}"), &format!("/home/b{index}"));
        wanted.name = format!("Regel {index}");
        scene
            .run_in(
                mode,
                "syncRules.create",
                json_of(&wanted),
                &CancellationToken::new(),
            )
            .await
            .expect("confirmed");
        assert_eq!(scene.asked().len(), index + 1, "{mode:?}");
    }
    // The chat does not ask a second time for what asks itself; reading asks neither.
    let confirming = scene.agent.confirming_action_ids();
    for action in ["syncRules.create", "syncRules.update", "syncRules.delete"] {
        assert!(confirming.contains(&action), "{action}");
    }
    for action in ["syncRules.list", "syncRules.status"] {
        assert!(!confirming.contains(&action), "{action}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn no_answer_or_a_cancelled_turn_changes_nothing() {
    let scene = Scene::with_confirm(
        SyncRuleConfirm::with_timeout(Duration::from_millis(50)),
        false,
    );
    scene.permit(true);
    let timed_out = scene
        .run("syncRules.create", json_of(&draft("/home/a", "/home/b")))
        .await
        .expect_err("no answer");
    assert_eq!(timed_out.code, "denied_by_user");

    let scene = Scene::with_confirm(SyncRuleConfirm::with_timeout(Duration::from_secs(5)), false);
    scene.permit(true);
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        stop.cancel();
    });
    let cancelled = scene
        .run_in(
            PermissionMode::Manual,
            "syncRules.create",
            json_of(&draft("/home/a", "/home/b")),
            &cancel,
        )
        .await
        .expect_err("cancelled");
    assert_eq!(cancelled.code, "denied_by_user");
    assert!(scene.rules().await.is_empty());
    assert_eq!(scene.asked().len(), 1);
}
