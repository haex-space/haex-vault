//! That a stop or a closing vault ends the running program and its request.

use super::*;

#[tokio::test]
async fn a_stop_ends_the_running_program() {
    let fixture = Fixture::new().await;
    let pidfile = fixture.path("pid");
    let program = fixture.stub(&format!(
        "echo $$ > '{pid}'\ncat <<'EOF'\n{INIT}\nEOF\nsleep 30",
        pid = pidfile.display()
    ));
    let adapter = fixture.adapter(&program, fixture.context());
    let stream = adapter.stream_chat(request("abacusai")).await.unwrap();
    let pid = fixture.read("pid").trim().to_owned();
    assert!(alive(&pid), "the program runs");

    stream.abort_handle().abort();

    assert!(
        wait_until_gone(&pid).await,
        "the program was ended by the stop"
    );
}

#[tokio::test]
async fn a_closing_vault_ends_the_running_program_and_the_request() {
    let fixture = Fixture::new().await;
    let pidfile = fixture.path("pid");
    let program = fixture.stub(&format!(
        "echo $$ > '{pid}'\ncat <<'EOF'\n{INIT}\nEOF\nsleep 30",
        pid = pidfile.display()
    ));
    let context = fixture.context();
    let children = context.children.clone();
    let adapter = fixture.adapter(&program, context);
    let stream = adapter.stream_chat(request("abacusai")).await.unwrap();
    let pid = fixture.read("pid").trim().to_owned();
    assert!(alive(&pid), "the program runs");

    // What the close of the vault does to every child it started.
    children.kill_all();

    let (_, done, error) = collect(stream).await;
    assert!(
        done.is_none() && error.is_some(),
        "the request ends, not finished"
    );
    assert!(wait_until_gone(&pid).await, "the program is gone");
}
