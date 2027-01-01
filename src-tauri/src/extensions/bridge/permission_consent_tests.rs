use super::*;

fn event() -> PermissionRequestEvent {
    PermissionRequestEvent {
        request_id: "r".into(),
        extension_id: "e".into(),
        display_name: "Calendar".into(),
        kind: "filesystem".into(),
        action: "readWrite".into(),
        target: "/home/u/notes".into(),
        declared: false,
        device_scoped: false,
        address_class: None,
        all_ports: false,
        target_missing: false,
        by_agent: false,
        encrypted_folder: None,
        models: None,
        default_model: None,
        destination: None,
        transfer: None,
    }
}

#[test]
fn the_facts_name_the_extension_the_permission_and_its_target() {
    let asked = facts(&event());

    assert_eq!(asked.kind, ConsentKind::ExtensionPermission);
    assert_eq!(asked.asker, Asker::Claimed("Calendar".into()));
    assert_eq!(asked.action.as_deref(), Some("filesystem.readWrite"));
    assert_eq!(asked.target.as_deref(), Some("/home/u/notes"));
    assert!(asked.writes);
    assert_eq!(asked.effect, Effect::ForGood);
    assert_eq!(missing(&event()), None);
}

#[test]
fn a_question_about_a_missing_extension_offers_no_yes() {
    let mut event = event();
    event.target_missing = true;

    assert_eq!(missing(&event), Some(Missing::YesNotOffered));
}
