//! Imported icons, who may import, key material in fixtures and reference placeholders.

use super::*;

#[tokio::test]
async fn the_picture_of_an_imported_icon_comes_back_and_only_for_the_user() {
    let f = fixture();
    run(&f, keepass_request(&f, PASSWORD), OnDuplicate::Create)
        .await
        .expect("import");
    let icon: String =
        f.db.with_connection(|c| {
            Ok(c.query_row(
                "SELECT icon FROM haex_passwords_item_details WHERE title = 'Mail'",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("icon");
    let hash = icon
        .strip_prefix("binary:")
        .expect("binary icon")
        .to_string();
    let bytes = f
        .service
        .icon_preview(&Caller::User, hash.clone())
        .await
        .expect("preview");
    assert!(bytes.starts_with(b"\x89PNG"));
    assert!(matches!(
        f.service.icon_preview(&Caller::BuiltinAgent, hash).await,
        Err(HaexError::PasswordsForbidden)
    ));
    assert!(matches!(
        f.service
            .icon_preview(&Caller::User, "no-such-hash".to_string())
            .await,
        Err(HaexError::PasswordsNotFound)
    ));
}

#[tokio::test]
async fn nobody_but_the_user_may_import() {
    let f = fixture();
    let request = || file_request(ImportSource::Bitwarden, "bitwarden.json");
    assert!(matches!(
        f.service
            .import_preview(&Caller::BuiltinAgent, Paths, request())
            .await,
        Err(HaexError::PasswordsForbidden)
    ));
    assert!(matches!(
        f.service
            .import_run(
                &Caller::BuiltinAgent,
                Paths,
                request(),
                OnDuplicate::Create,
                &AtomicBool::new(false),
                &|_| {}
            )
            .await,
        Err(HaexError::PasswordsForbidden)
    ));
}

#[test]
fn the_fixture_directory_holds_no_key_material() {
    let patterns = [
        "PRIVATE KEY-----",
        "BEGIN RSA",
        "BEGIN EC ",
        "BEGIN OPENSSH",
        "BEGIN ENCRYPTED",
        "ghp_",
        "xoxb-",
        "sk-ant-",
        "AKIA",
    ];
    for entry in std::fs::read_dir(fixtures_dir()).expect("dir") {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).expect("text file");
        for pattern in patterns {
            assert!(
                !text.contains(pattern),
                "{} holds {pattern}",
                path.display()
            );
        }
        let _ = params![];
    }
}

#[tokio::test]
async fn keepass_references_become_placeholders_on_the_imported_entries() {
    use haex_lib::passwords::model::SecretField;
    let f = fixture();
    let kdbx = f.dir.path().join("references.kdbx");
    std::fs::write(&kdbx, kdbx_fixture::with_references()).expect("write kdbx");
    let key = f.dir.path().join("fixture.key");
    std::fs::write(&key, KEY_FILE).expect("write key file");
    let request = ImportRequest {
        source: ImportSource::Keepass,
        file: chosen(&kdbx),
        password: Some(Zeroizing::new(PASSWORD.to_string())),
        key_file: Some(chosen(&key)),
    };
    let report = run(&f, request, OnDuplicate::Create).await.expect("import");
    // By id and by a unique title: converted; by a title two entries contain: text.
    assert_eq!(report.references_converted, 2);
    assert_eq!(report.references_left_as_text, 1);
    let (zweit, konto): (String, String) =
        f.db.with_connection(|c| {
            let id = |title: &str| -> Result<String, haex_crdt::rusqlite::Error> {
                c.query_row(
                    "SELECT id FROM haex_passwords_item_details WHERE title = ?1",
                    params![title],
                    |r| r.get(0),
                )
            };
            Ok((id("Zweit")?, id("Konto")?))
        })
        .expect("ids");
    let detail = f
        .service
        .get_item(&Caller::User, zweit.clone())
        .await
        .expect("zweit");
    assert_eq!(
        detail.header.username.as_deref(),
        Some(format!("{{${konto}:username}}").as_str())
    );
    assert_eq!(detail.note.as_deref(), Some("see {REF:P@T:Kont}"));
    let password = f
        .service
        .reveal(&Caller::User, zweit, SecretField::Password)
        .await
        .expect("reveal");
    assert_eq!(password.value.as_str(), format!("{MARKER}-konto"));
    assert!(!render_text(&report).contains(MARKER));
}
