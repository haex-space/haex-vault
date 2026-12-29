//! The rights group `desktop` (spec 126 T025, FR-001 to FR-003): its levels, its row, its JSON form
//! and the scopes it opens.

use serde_json::json;

use super::grant_rows::{rights_of, rows_of, GrantRow};
use super::grants::{
    covers_local, covers_whole_area, default_rights, offers, AccessLevel, ContactsRights,
    DesktopLevel, MemoryLevel, OperateLevel, PasswordLevel, PasswordRights, Reach, Rights,
    PROFILE_OPERATE_SCOPES,
};
use crate::chat::tools::action_tool::ActionEffect::{Read, Write};
use crate::chat::tools::action_tool::AgentActionDef;

fn action(scope: &str, effect: &str) -> AgentActionDef {
    serde_json::from_value(json!({
        "toolName": scope.replace('.', "_"),
        "actionId": scope,
        "description": "d",
        "inputSchema": { "type": "object" },
        "effect": effect,
        "scope": scope,
        "runner": "native",
    }))
    .expect("definition")
}

fn with(level: DesktopLevel) -> Rights {
    Rights {
        desktop: level,
        ..Rights::default()
    }
}

fn row(key: &str, level: &str) -> GrantRow {
    GrantRow {
        group: "desktop".to_owned(),
        key: key.to_owned(),
        level: level.to_owned(),
        tags: None,
    }
}

#[test]
fn nobody_has_it_before_the_user_gives_it() {
    assert_eq!(default_rights().desktop, DesktopLevel::Off, "\"Standard\"");
    let mut stored = rows_of(&default_rights());
    stored.retain(|row| row.group != "desktop");
    assert_eq!(
        rights_of(stored).desktop,
        DesktopLevel::Off,
        "a profile stored before this right existed"
    );
}

#[test]
fn every_level_reads_back_and_off_has_no_row() {
    for (level, stored) in [
        (DesktopLevel::Off, vec![]),
        (DesktopLevel::Look, vec![row("", "look")]),
        (DesktopLevel::Operate, vec![row("", "operate")]),
    ] {
        let mut rows = rows_of(&with(level));
        assert_eq!(rights_of(rows.clone()).desktop, level);
        rows.retain(|row| row.group == "desktop");
        assert_eq!(rows, stored, "{level:?}");
    }
}

#[test]
fn a_row_this_build_cannot_read_gives_nothing() {
    for unknown in [row("", "admin"), row("", ""), row("other", "operate")] {
        assert_eq!(
            rights_of([unknown.clone()]).desktop,
            DesktopLevel::Off,
            "{unknown:?}"
        );
    }
}

#[test]
fn the_window_leaves_it_out_when_it_is_off() {
    let json = |level| serde_json::to_value(with(level)).expect("json");
    assert_eq!(json(DesktopLevel::Off).get("desktop"), None);
    assert_eq!(json(DesktopLevel::Look)["desktop"], json!("look"));
    assert_eq!(json(DesktopLevel::Operate)["desktop"], json!("operate"));
    let parsed: Rights = serde_json::from_value(json!({ "operate": {} })).expect("rights");
    assert_eq!(parsed.desktop, DesktopLevel::Off);
}

#[test]
fn looking_does_not_cover_operating() {
    let catalog = [
        action("desktop.look", "read"),
        action("desktop.operate", "write"),
    ];
    let reach = Reach {
        native: ["desktop.look", "desktop.operate"].into(),
        ..Reach::default()
    };
    for (level, expected) in [
        (DesktopLevel::Off, vec![]),
        (DesktopLevel::Look, vec!["desktop.look"]),
        (
            DesktopLevel::Operate,
            vec!["desktop.look", "desktop.operate"],
        ),
    ] {
        let rights = with(level);
        let local: Vec<_> = catalog
            .iter()
            .filter(|def| covers_local(&rights, def))
            .map(|def| def.action_id.as_str())
            .collect();
        assert_eq!(local, expected, "the built-in agent at {level:?}");
        let external: Vec<_> = offers(&rights, &reach, &catalog)
            .into_iter()
            .map(|def| def.action_id.as_str())
            .collect();
        assert_eq!(external, expected, "an external agent at {level:?}");
    }
}

#[test]
fn no_other_right_opens_the_screen() {
    let rights = Rights {
        operate: PROFILE_OPERATE_SCOPES
            .iter()
            .map(|scope| ((*scope).to_owned(), OperateLevel::Write))
            .collect(),
        commands: true,
        all_extensions: true,
        ..default_rights()
    };
    for scope in ["desktop.look", "desktop.operate"] {
        assert!(!covers_local(&rights, &action(scope, "read")), "{scope}");
    }
}

/// Clicks in the window run as the user, who has no limits (`contracts/input-gate.md`).
#[test]
fn a_right_with_a_limit_opens_no_area_for_clicks() {
    let passwords = |level, tags: Option<&str>| Rights {
        passwords: Some(PasswordRights {
            level,
            tags: tags.map(|tag| vec![tag.to_owned()]),
            default_tag: None,
        }),
        ..Rights::default()
    };
    let read = passwords(PasswordLevel::Read, None);
    for scope in ["passwords.read", "passwords.secret"] {
        assert!(covers_whole_area(&read, scope, Read), "{scope}");
    }
    assert!(!covers_whole_area(&read, "passwords.read", Write));
    let all = passwords(PasswordLevel::ReadWrite, None);
    assert!(covers_whole_area(&all, "passwords.read", Write));
    for limited in [
        passwords(PasswordLevel::ReadWrite, Some("dev")),
        passwords(PasswordLevel::Read, Some("dev")),
        Rights::default(),
    ] {
        for scope in ["passwords.read", "passwords.secret"] {
            assert!(
                !covers_whole_area(&limited, scope, Read),
                "{scope} with {:?}",
                limited.passwords
            );
        }
    }

    let contacts = |all, group: Option<AccessLevel>| Rights {
        contacts: ContactsRights {
            all,
            groups: group
                .map(|level| ("family".to_owned(), level))
                .into_iter()
                .collect(),
        },
        ..Rights::default()
    };
    let read = contacts(Some(AccessLevel::Read), None);
    assert!(covers_whole_area(&read, "contacts.read", Read));
    assert!(!covers_whole_area(&read, "contacts.write", Write));
    for limited in [
        contacts(None, Some(AccessLevel::ReadWrite)),
        contacts(Some(AccessLevel::ReadWrite), Some(AccessLevel::Denied)),
        contacts(Some(AccessLevel::Denied), None),
    ] {
        assert!(
            !covers_whole_area(&limited, "contacts.read", Read),
            "{:?}",
            limited.contacts
        );
    }
}

#[test]
fn areas_without_a_right_over_all_of_them_stay_shut() {
    let rights = Rights {
        memory: MemoryLevel::ReadWrite,
        ..default_rights()
    };
    assert!(covers_whole_area(&rights, "memory.write", Write));
    for scope in ["files.read", "browser", "guardrails", "unknown"] {
        assert!(!covers_whole_area(&rights, scope, Read), "{scope}");
    }
}
