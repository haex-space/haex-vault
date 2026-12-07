//! Grants for extension tools, file and contact tools and the password group.

use super::*;

/// US4: an agent sees and calls only the tools of the extensions granted to it; a new extension
/// is not granted, and haex-vault's own tools never come through this group.
#[test]
fn only_tools_of_granted_extensions_are_offered_and_callable() {
    let mail = Uuid::from_u128(1);
    let notes = Uuid::from_u128(2);
    let tools: Vec<Arc<dyn Tool>> = vec![
        extension_tool(mail, "x_mail_count"),
        extension_tool(notes, "x_notes_count"),
        Arc::new(AskUserTool),
    ];
    assert!(extension_offers(&default_rights(), &tools).is_empty());

    let rights = Rights {
        extensions: [mail].into_iter().collect(),
        ..default_rights()
    };
    let offered: Vec<&str> = extension_offers(&rights, &tools)
        .iter()
        .map(|tool| tool.name())
        .collect();
    assert_eq!(offered, ["x_mail_count"]);
    assert!(check_extension_tool(&rights, &tools, "x_mail_count").is_some());
    assert!(check_extension_tool(&rights, &tools, "x_notes_count").is_none());
    assert!(check_extension_tool(&rights, &tools, "ask_user").is_none());
    assert!(check_extension_tool(&rights, &tools, "x_mail_gone").is_none());
}

/// Spec 083 plan Q3: "Alle Erweiterungen" covers every extension's tools, one installed later too,
/// and still never haex-vault's own tools.
#[test]
fn all_extensions_cover_every_extension_tool_but_no_tool_of_haex() {
    let tools: Vec<Arc<dyn Tool>> = vec![
        extension_tool(Uuid::from_u128(1), "x_mail_count"),
        extension_tool(Uuid::from_u128(99), "x_later_count"),
        Arc::new(AskUserTool),
    ];
    let rights = Rights {
        all_extensions: true,
        ..default_rights()
    };
    let offered: Vec<&str> = extension_offers(&rights, &tools)
        .iter()
        .map(|tool| tool.name())
        .collect();
    assert_eq!(offered, ["x_mail_count", "x_later_count"]);
    assert!(check_extension_tool(&rights, &tools, "x_later_count").is_some());
    assert!(check_extension_tool(&rights, &tools, "ask_user").is_none());
}

/// US5, research R3: a data scope opens once any row covers its kind and action; an external agent
/// has no device grant without a row, and a denied `*` takes all contacts away.
#[test]
fn rows_of_agent_file_permissions_open_their_data_scopes() {
    assert_eq!(
        DataRights::of(&AgentGrants::default(), &[]),
        DataRights::default()
    );
    let device = AgentGrants {
        device: Some(DeviceGrant::Granted),
        ..AgentGrants::default()
    };
    let opened = DataRights::of(&device, &[]);
    assert!(opened.files_read && opened.files_write);
    let reading = AgentGrants::default().with_storage("s3", StorageGrant::Read);
    let opened = DataRights::of(&reading, &[]);
    assert!(opened.files_read && !opened.files_write);
    let denied = AgentGrants::default().with_storage("s3", StorageGrant::Denied);
    assert_eq!(DataRights::of(&denied, &[]), DataRights::default());
    let mut folder = AgentGrants::default();
    folder.folders.insert(
        "s3/f1".to_owned(),
        FolderGrant {
            grant: StorageGrant::ReadWrite,
            reach: Locality::Cloud,
        },
    );
    assert!(DataRights::of(&folder, &[]).files_write);

    let contacts = |rows: &[(&str, AgentFileStatus)]| {
        let rows: Vec<_> = rows
            .iter()
            .map(|(target, status)| ((*target).to_owned(), *status))
            .collect();
        DataRights::of(&AgentGrants::default(), &rows)
    };
    let reading = contacts(&[("*", AgentFileStatus::Read)]);
    assert!(reading.contacts_read && !reading.contacts_write);
    assert!(contacts(&[("group:g1", AgentFileStatus::ReadWrite)]).contacts_write);
    assert_eq!(
        contacts(&[
            ("*", AgentFileStatus::Denied),
            ("group:g1", AgentFileStatus::Read)
        ]),
        DataRights::default()
    );
}

/// FR-012, FR-020: file and contact tools need a row of the agent and a native executor that
/// serves external agents; a native action whose executor serves only the built-in agent is never
/// offered, whatever the rights.
#[test]
fn data_tools_need_a_row_and_an_executor_for_external_agents() {
    let catalog = vec![
        native_action("files.list", "files.read", "read"),
        native_action("files.delete", "files.write", "destructive"),
        native_action("contacts.get", "contacts.read", "read"),
        native_action("contacts.share", "contacts.read", "destructive"),
        action("files.show", "files.write", "read", true),
    ];
    let served = ["files.list", "files.delete", "contacts.get"];
    let reach = |data: DataRights| Reach {
        data,
        native: served.into_iter().collect(),
    };
    let rights = default_rights();
    assert!(offers(&rights, &reach(DataRights::default()), &catalog).is_empty());

    let everything = reach(DataRights {
        files_read: true,
        files_write: true,
        contacts_read: true,
        contacts_write: true,
        ..DataRights::default()
    });
    assert_eq!(
        names(offers(&rights, &everything, &catalog)),
        ["files.list", "files.delete", "contacts.get"]
    );
    assert!(check(&rights, &everything, &catalog, "contacts_share").is_none());
    assert!(check(&rights, &everything, &catalog, "files_show").is_none());

    let reading = reach(DataRights {
        files_read: true,
        ..DataRights::default()
    });
    assert_eq!(names(offers(&rights, &reading, &catalog)), ["files.list"]);
    assert!(check(&rights, &reading, &catalog, "files_delete").is_none());
}

/// US5, FR-019: the group `passwords` opens the search and the single secret, nothing else; its
/// grant reaches the tags it names, or every entry without tags.
#[test]
fn the_password_group_opens_search_and_secret_within_its_tags() {
    let catalog = vec![
        action("passwords.items.search", "passwords.read", "read", true),
        action("passwords.secret.get", "passwords.secret", "read", false),
    ];
    assert!(offers(&default_rights(), &Reach::default(), &catalog).is_empty());
    let dev = PasswordRights {
        level: PasswordLevel::Read,
        tags: Some(vec!["dev".to_owned()]),
        default_tag: None,
    };
    let rights = Rights {
        passwords: Some(dev.clone()),
        ..default_rights()
    };
    assert_eq!(
        names(offers(&rights, &Reach::default(), &catalog)),
        ["passwords.items.search", "passwords.secret.get"]
    );
    assert_eq!(
        dev.grants(),
        [crate::passwords::access::Grant::new(
            crate::passwords::access::GrantAction::Read,
            crate::passwords::access::Scope::tags(["dev"])
        )]
    );
    let every = PasswordRights {
        level: PasswordLevel::ReadWrite,
        tags: None,
        default_tag: None,
    };
    assert_eq!(
        every.grants(),
        [crate::passwords::access::Grant::new(
            crate::passwords::access::GrantAction::ReadWrite,
            crate::passwords::access::Scope::All
        )]
    );
    let empty = Rights {
        passwords: Some(PasswordRights {
            level: PasswordLevel::Read,
            tags: Some(vec![" ".to_owned()]),
            default_tag: None,
        }),
        ..default_rights()
    };
    assert_eq!(validate(&empty), Err(InvalidRights::EmptyTags));
}
