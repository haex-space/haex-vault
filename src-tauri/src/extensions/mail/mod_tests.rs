use super::*;

#[test]
fn only_this_device_may_be_reached_without_encryption() {
    for host in ["localhost", "127.0.0.1", "::1", "[::1]", "LOCALHOST"] {
        assert!(
            check_server(host, 1143, ConnectionSecurity::None).is_ok(),
            "{host}"
        );
    }
    for host in ["imap.example.org", "192.168.1.2", "localhost.example.org"] {
        assert!(
            check_server(host, 143, ConnectionSecurity::None).is_err(),
            "{host}"
        );
        assert!(
            check_server(host, 143, ConnectionSecurity::StartTls).is_ok(),
            "{host}"
        );
    }
    assert!(check_server("", 993, ConnectionSecurity::Tls).is_err());
    assert!(check_server("a b", 993, ConnectionSecurity::Tls).is_err());
    assert!(check_server("imap.example.org", 0, ConnectionSecurity::Tls).is_err());
}

#[test]
fn a_flag_is_a_system_flag_or_an_atom_and_never_ends_the_command() {
    for ok in ["\\Seen", "\\Flagged", "$Forwarded", "Junk", "NonJunk"] {
        assert!(check_flag(ok).is_ok(), "{ok}");
    }
    for bad in [
        "",
        "\\",
        "Seen)",
        "(Seen",
        "a b",
        "x\r\nA1 DELETE INBOX",
        "\"quoted\"",
        "{5}",
        "\\Seen\\Deleted",
        "ä",
    ] {
        assert!(check_flag(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_mailbox_name_has_no_control_characters() {
    assert!(check_mailbox("INBOX").is_ok());
    assert!(check_mailbox("Gesendete Objekte/2026").is_ok());
    assert!(check_mailbox("").is_err());
    assert!(check_mailbox("INBOX\r\nA1 LOGOUT").is_err());
}

#[test]
fn errors_name_no_secret_and_map_to_bridge_codes() {
    let auth: BridgeError = MailError::Auth.into();
    assert_eq!(auth.code.as_u16(), 2005);
    assert!(!auth.message.contains("password"));
    let large: BridgeError = MailError::TooLarge.into();
    assert_eq!(large.code.as_u16(), 7000);
    let invalid: BridgeError = MailError::Invalid("x".into()).into();
    assert_eq!(invalid.code.as_u16(), 3001);
}

#[test]
fn only_a_refused_login_names_its_kind() {
    let auth: BridgeError = MailError::Auth.into();
    assert_eq!(auth.code.as_u16(), 2005);
    assert_eq!(auth.details, Some(json!({ "kind": "authRefused" })));
    for other in [
        MailError::Connect("imap.example.org:993".into()),
        MailError::Tls("expired".into()),
        MailError::Imap("NO".into()),
        MailError::Smtp("550".into()),
        MailError::Timeout,
    ] {
        let bridge: BridgeError = other.into();
        assert_eq!(bridge.details, None);
    }
}

#[test]
fn a_date_is_a_real_day_written_year_month_day() {
    assert_eq!(parse_date("2026-01-02"), Some((2026, 1, 2)));
    assert_eq!(parse_date("2024-02-29"), Some((2024, 2, 29)), "a leap year");
    for bad in [
        "2026-02-29",
        "2026-13-01",
        "2026-00-10",
        "2026-04-31",
        "26-01-02",
        "2026-1-2",
        "2026-01-02-03",
        "yesterday",
        "",
    ] {
        assert_eq!(parse_date(bad), None, "{bad:?}");
    }
}

#[test]
fn a_search_needs_a_criterion_and_texts_that_cannot_end_the_command() {
    let text = |t: &str| SearchCriteria {
        text: Some(t.into()),
        ..SearchCriteria::default()
    };
    assert!(check_criteria(&SearchCriteria::default()).is_err());
    assert!(check_criteria(&text("Rechnung")).is_ok());
    assert!(check_criteria(&text(&"a".repeat(MAX_SEARCH_TEXT))).is_ok());
    assert!(check_criteria(&text(&"a".repeat(MAX_SEARCH_TEXT + 1))).is_err());
    for bad in ["", "  ", "a\r\nA1 DELETE INBOX", "a\0b", "tab\there"] {
        assert!(check_criteria(&text(bad)).is_err(), "{bad:?}");
    }
    let flags = SearchCriteria {
        unseen: Some(false),
        ..SearchCriteria::default()
    };
    assert!(
        check_criteria(&flags).is_ok(),
        "a flag alone is a criterion"
    );
    let date = SearchCriteria {
        before: Some("2026-02-30".into()),
        ..SearchCriteria::default()
    };
    assert!(check_criteria(&date).is_err());
}

fn local(port: u16) -> ServerConfig {
    ServerConfig {
        host: "127.0.0.1".into(),
        port,
        security: ConnectionSecurity::None,
        username: "user".into(),
        password: "secret-password".into(),
    }
}

/// A failed connection names the server and the cause, never the password: a closed port says
/// so, and a server that accepts but sends no IMAP greeting (a wrong port) says that.
#[tokio::test]
async fn a_failed_connection_names_the_server_and_why() {
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let Err(MailError::Connect(why)) = connect::imap_login(&local(port)).await else {
        panic!("a closed port is a failed connection");
    };
    assert!(why.starts_with(&format!("127.0.0.1:{port}: ")), "{why}");
    assert!(!why.contains("secret-password"), "{why}");

    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = silent.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (socket, _) = silent.accept().await.unwrap();
        drop(socket);
    });
    let error = match connect::imap_login(&local(port)).await {
        Err(error) => error,
        Ok(_) => panic!("a server without a greeting is no IMAP server"),
    };
    server.await.unwrap();
    let text = error.to_string();
    assert!(
        text.starts_with(&format!(
            "could not connect to the server: 127.0.0.1:{port}: no IMAP greeting: "
        )),
        "{text}"
    );
    assert!(!text.contains("secret-password"), "{text}");
}

/// A password with a line break never reaches the server and is not called a broken connection.
#[tokio::test]
async fn a_login_with_a_line_break_is_invalid_not_a_broken_connection() {
    use tokio::io::AsyncWriteExt;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        socket.write_all(b"* OK ready\r\n").await.unwrap();
        socket.shutdown().await.unwrap();
    });
    let mut config = local(port);
    config.password = "secret\npassword".into();
    let result = connect::imap_login(&config).await;
    server.await.unwrap();
    let Err(MailError::Invalid(why)) = result else {
        panic!("a line break in the login is invalid input");
    };
    assert!(!why.contains("secret"), "{why}");
}
