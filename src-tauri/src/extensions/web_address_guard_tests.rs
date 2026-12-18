//! What a name or a peer address must not reach (spec 123 FR-013, FR-015): no lookup for a name that
//! only denials mention, and no answer read from a port the host listens on.

use super::*;
use crate::extensions::web_address::refuse_own_peer;

#[tokio::test]
async fn a_name_only_denials_mention_is_not_resolved() {
    // FR-013: a name that rows only deny must not reach the resolver, however the rows are cut.
    for rows in [
        vec![denied("*", "https://secret.example.org/*")],
        vec![denied("GET", "*.example.org")],
        vec![denied("*", "*")],
        // A denial for a class the name would only reach after a lookup, and nothing that allows.
        vec![denied("*", "loopback+https://secret.example.org/*")],
    ] {
        let table = Table::with("secret.example.org", &[&["203.0.113.9"]]);
        let error = vet(&table, &rows, &get(), "https://secret.example.org/")
            .await
            .expect_err("no row allows the name");
        let code = error.code.as_u16();
        assert!(
            code == 1002 || code == 1004,
            "a refusal or a question, never a connection: {error:?}"
        );
        assert_eq!(
            table.lookups(),
            0,
            "a name only denials mention is not resolved"
        );
    }
    // A denial beside an allowing row still lets the name be resolved (the test above this one
    // relies on it to refuse the loopback answer).
    let table = Table::with("app.example.org", &[&["203.0.113.9"]]);
    let rows = [
        grant("*", "*.example.org"),
        denied("*", "loopback+https://app.example.org/*"),
    ];
    vet(&table, &rows, &get(), "https://app.example.org/")
        .await
        .expect("the public answer is allowed");
    assert_eq!(table.lookups(), 1);
}

#[tokio::test]
async fn a_connection_to_an_own_port_is_refused_after_the_connect() {
    // A listener that started after the check: the client connects, and the answer is refused
    // by the address the connection really has.
    let own = bind_tcp(("127.0.0.1", 0)).await.unwrap();
    let port = own.local_addr().unwrap().port();
    // The listener stays registered as the host's own until the check has run.
    let (done, finished) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut stream, _) = own.accept().await.unwrap();
        let mut buffer = [0u8; 1024];
        let _ = stream.read(&mut buffer).await;
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nhi")
            .await;
        let _ = finished.await;
    });
    let response = crate::extensions::web::shared_client()
        .get(format!("http://127.0.0.1:{port}/"))
        .send()
        .await
        .expect("the listener answers");
    let peer = response.remote_addr();
    let Err(error) = refuse_own_peer(&get(), peer) else {
        panic!("an own peer: the connection has the address {peer:?}, the own port is {port}");
    };
    assert_eq!(error.code.as_u16(), 1002, "{error:?}");
    assert_eq!(details(&error)["reason"], "refused_address");
    drop(done);
    // A peer that is not an own port, and a connection without one, pass.
    assert!(refuse_own_peer(&get(), Some("203.0.113.9:443".parse().unwrap())).is_ok());
    assert!(refuse_own_peer(&get(), None).is_ok());
}
