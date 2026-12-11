use std::sync::Arc;

use haex_crdt::{AuthContext, Authorization, GuardedWriteOptions, SqlGuard};

use super::*;
use crate::extensions::sql::test_support::t;
use crate::sync::test_support::Device;

const PAGES: &str = "CREATE TABLE t:pages (id TEXT PRIMARY KEY NOT NULL, body TEXT)";

fn ddl(device: &Device, sql: &str) {
    let guard = SqlGuard {
        authorizer: Arc::new(|_: &AuthContext<'_>| Authorization::Allow),
        progress: None,
        max_value_bytes: None,
    };
    let sql = t(sql);
    device
        .db()
        .write_guarded_with(
            &guard,
            GuardedWriteOptions {
                schema_mode: true,
                local: false,
            },
            |tx| tx.execute(&sql, &[]).map(drop),
        )
        .expect("ddl");
}

fn write(device: &Device, sql: &str) {
    let sql = t(sql);
    device
        .db()
        .write(|tx| tx.execute(&sql, &[]).map(drop))
        .expect("write");
}

#[tokio::test]
async fn the_advertised_progress_follows_a_lifted_cap() {
    let (x, a) = (Device::new(), Device::new());
    ddl(&x, PAGES);
    write(&x, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    a.pull_from(&x);

    let advertised = own_progress(&a.replica).await.expect("progress");
    assert_eq!(advertised, a.replica.served().expect("served"));
    assert!(
        progress::has_more(&a.replica.progress().expect("progress"), &advertised),
        "a advertises the cap, not its stored progress"
    );

    // The migration is a schema-mode write: haex-crdt applies what it held right after it.
    ddl(&a, PAGES);

    let lifted = own_progress(&a.replica).await.expect("progress");
    assert_ne!(
        lifted, advertised,
        "the lifted cap changes what a advertises"
    );
    assert_eq!(lifted, a.replica.progress().expect("progress"));
}
