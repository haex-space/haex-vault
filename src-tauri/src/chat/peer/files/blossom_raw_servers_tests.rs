//! Servers on this machine for the stall and mismatch tests of the Blossom client: one that
//! answers and then stays silent, one that never answers and one that trickles.

use super::*;

/// A server on this machine that answers every `GET` with a head that declares `declared` bytes,
/// sends `body` and then stays silent (or hangs up when `hang_up`). Its own server and the address
/// of a blob named `hash`.
pub(super) async fn answers_then_stays_silent(
    declared: usize,
    body: Vec<u8>,
    hang_up: bool,
    patience: Patience,
    hash: &str,
) -> (Server, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let body = body.clone();
            tokio::spawn(async move {
                let mut seen = Vec::new();
                let mut buf = [0; 1024];
                while !seen.ends_with(b"\r\n\r\n") {
                    match socket.read(&mut buf).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => seen.extend_from_slice(&buf[..n]),
                    }
                }
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {declared}\r\n\r\n");
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
                if !hang_up {
                    std::future::pending::<()>().await;
                }
            });
        }
    });
    let base = format!("http://127.0.0.1:{port}/");
    let server = Server::new(&base, &SystemResolver)
        .await
        .expect("a local server is allowed")
        .with_patience(patience);
    (server, format!("{base}{hash}"))
}

pub(super) const QUICK: Patience = Patience {
    stall: Duration::from_millis(300),
    answer: Duration::from_secs(2),
};

/// Runs `handler` for every connection to a server on this machine; answers its port.
pub(super) async fn serve_raw<F, Fut>(handler: F) -> u16
where
    F: Fn(TcpStream) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(handler(socket));
        }
    });
    port
}

/// Reads what the client sends up to the end of its request head.
pub(super) async fn read_head(socket: &mut TcpStream) -> bool {
    let mut seen = Vec::new();
    let mut buf = [0; 1024];
    while !seen.windows(4).any(|window| window == b"\r\n\r\n") {
        match socket.read(&mut buf).await {
            Ok(0) | Err(_) => return false,
            Ok(n) => seen.extend_from_slice(&buf[..n]),
        }
    }
    true
}

/// A server that reads every request head and never answers.
pub(super) async fn never_answers(patience: Patience) -> Server {
    let port = serve_raw(|mut socket| async move {
        if read_head(&mut socket).await {
            std::future::pending::<()>().await;
        }
    })
    .await;
    Server::new(&format!("http://127.0.0.1:{port}/"), &SystemResolver)
        .await
        .expect("a local server is allowed")
        .with_patience(patience)
}

/// A server that answers at once with a head declaring all `pieces`, sends them `gap` apart and
/// hangs up. Its own server and the address of a blob named `hash`.
pub(super) async fn trickles(
    pieces: Vec<Vec<u8>>,
    gap: Duration,
    patience: Patience,
    hash: &str,
) -> (Server, String) {
    let declared: usize = pieces.iter().map(Vec::len).sum();
    let port = serve_raw(move |mut socket| {
        let pieces = pieces.clone();
        async move {
            if !read_head(&mut socket).await {
                return;
            }
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {declared}\r\n\r\n");
            let _ = socket.write_all(head.as_bytes()).await;
            for piece in pieces {
                tokio::time::sleep(gap).await;
                if socket.write_all(&piece).await.is_err() {
                    return;
                }
            }
        }
    })
    .await;
    let base = format!("http://127.0.0.1:{port}/");
    let server = Server::new(&base, &SystemResolver)
        .await
        .expect("a local server is allowed")
        .with_patience(patience);
    (server, format!("{base}{hash}"))
}
