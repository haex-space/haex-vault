//! What each scope and level of a grant offers and refuses to an agent.

use super::*;

#[test]
fn each_scope_and_level_offers_exactly_its_effects() {
    let catalog = catalog();
    for scope in OPERATE_SCOPES {
        assert_eq!(
            names(offers(
                &only(scope, OperateLevel::Read),
                &Reach::default(),
                &catalog
            )),
            [format!("{scope}.read")],
            "{scope}: reading offers only reading"
        );
        assert_eq!(
            names(offers(
                &only(scope, OperateLevel::Write),
                &Reach::default(),
                &catalog
            )),
            [
                format!("{scope}.read"),
                format!("{scope}.write"),
                format!("{scope}.destroy")
            ],
            "{scope}: changing offers read, write and destructive"
        );
    }
    assert!(
        offers(&Rights::default(), &Reach::default(), &catalog).is_empty(),
        "no rights, no tools"
    );
}

#[test]
fn a_write_level_offers_changing_and_destroying() {
    let catalog = catalog();
    let rights = only("settings.device", OperateLevel::Write);
    assert!(check(
        &rights,
        &Reach::default(),
        &catalog,
        "settings_device_write"
    )
    .is_some());
    assert!(check(
        &rights,
        &Reach::default(),
        &catalog,
        "settings_device_destroy"
    )
    .is_some());
    let reading = only("settings.device", OperateLevel::Read);
    assert!(check(
        &reading,
        &Reach::default(),
        &catalog,
        "settings_device_write"
    )
    .is_none());
}

#[test]
fn guardrails_are_never_offered_and_never_granted() {
    let mut catalog = catalog();
    catalog.push(action(
        "settings.agents.mcp.enable",
        "guardrails",
        "write",
        false,
    ));
    let mut rights = default_rights();
    rights
        .operate
        .insert("guardrails".to_owned(), OperateLevel::Write);
    assert!(check(
        &rights,
        &Reach::default(),
        &catalog,
        "settings_agents_mcp_enable"
    )
    .is_none());
    assert!(!names(offers(&rights, &Reach::default(), &catalog))
        .contains(&"settings.agents.mcp.enable".to_owned()));
    assert_eq!(
        validate(&rights),
        Err(InvalidRights::Scope("guardrails".to_owned()))
    );
    assert_eq!(
        validate(&only("files.read", OperateLevel::Read)),
        Err(InvalidRights::Scope("files.read".to_owned())),
        "files are their own group"
    );
}

#[test]
fn actions_only_for_external_agents_are_offered() {
    let catalog = vec![action("chat.message.send", "chat.write", "write", false)];
    let rights = only("chat.write", OperateLevel::Write);
    assert_eq!(
        names(offers(&rights, &Reach::default(), &catalog)),
        ["chat.message.send"]
    );
}

#[test]
fn a_new_agent_may_read_everything_it_can_reach_and_nothing_more() {
    let rights = default_rights();
    assert_eq!(validate(&rights), Ok(()));
    assert_eq!(rights.operate.len(), OPERATE_SCOPES.len());
    assert!(rights
        .operate
        .values()
        .all(|level| *level == OperateLevel::Read));
}

#[test]
fn an_unknown_tool_is_refused_like_a_forbidden_one() {
    let catalog = catalog();
    assert!(check(
        &default_rights(),
        &Reach::default(),
        &catalog,
        "no_such_tool"
    )
    .is_none());
}
