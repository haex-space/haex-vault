//! The backend of the e2e scene `extension-backend` (spec 110, T057, quickstart §4). Operations:
//!
//! - `transform`: `{"text": "..."}` to the upper-cased text and `seen`, the number of calls this
//!   *instance* has handled. A fresh instance serves every call, so `seen` is always 1 (SC-005).
//! - `loop`: a loop of pure computation that never returns. It burns fuel fast, so on a desktop the
//!   host ends it with `out_of_cpu` before the wall clock, on a slow device with `timeout`.
//! - `wait`: never returns either, but reads the extension's storage in a loop. A read takes a
//!   database round trip and costs only the fuel of a host call, so the wall clock is the first
//!   bound and the host ends it with `timeout` (SC-002) or `cancelled`. (A cheaper request, such as
//!   the context, would run out of fuel first: one million of them fit in the fuel.)
//! - `activity`: `{"folder": "..."}` starts a shell session and a watch of the folder, so the
//!   extension has background activity without a frame (quickstart §4a). Either request may end
//!   the call with a permission question, so the caller repeats it after every answer; the watch
//!   is not doubled by a repeat, because a second watch of the same `ruleId` replaces the first.
//! - `foreign`: `{"table": "..."}` reads a table, which may belong to another extension; the host
//!   asks the user in the extension's name and the call ends with that answer (quickstart step 5).
//! - `host`: `{"method": "...", "params": {...}}` runs one host method and answers with its result, for
//!   the steps that need no more than that (a web fetch, a question the user answers late).

mod host;

use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{json, Value};

wit_bindgen::generate!({
    path: "wit",
    world: "backend",
});

/// Calls this instance has handled. Memory is dropped after every call, so it never passes 1.
static SEEN: AtomicU32 = AtomicU32::new(0);

struct Backend;

impl Guest for Backend {
    fn handle(invocation: String) -> Result<String, String> {
        let invocation: Value =
            serde_json::from_str(&invocation).map_err(|e| format!("not JSON: {e}"))?;
        if invocation["kind"].as_str() != Some("call") {
            return Err("unknown kind".to_owned());
        }
        let payload = &invocation["payload"];
        let result = match invocation["name"].as_str() {
            Some("transform") => transform(payload),
            Some("loop") => spin(),
            Some("wait") => wait(),
            Some("foreign") => foreign(payload),
            Some("activity") => activity(payload),
            Some("host") => pass_through(payload),
            other => Err(format!("unknown operation {other:?}")),
        }?;
        Ok(result.to_string())
    }
}

fn transform(payload: &Value) -> Result<Value, String> {
    let text = payload["text"].as_str().ok_or("the payload needs a text")?;
    let seen = SEEN.fetch_add(1, Ordering::SeqCst) + 1;
    Ok(json!({ "upper": text.to_uppercase(), "seen": seen }))
}

fn spin() -> Result<Value, String> {
    let mut n: u64 = 0;
    loop {
        n = std::hint::black_box(n.wrapping_add(1));
    }
}

fn wait() -> Result<Value, String> {
    loop {
        host::storage_get("wait").map_err(|e| e.message)?;
    }
}

fn activity(payload: &Value) -> Result<Value, String> {
    let folder = payload["folder"].as_str().ok_or("the payload needs a folder")?;
    // The watch comes first: the shell starts only once nothing is left to ask, so a repeat after
    // an answer never leaves a second shell behind.
    let started = host::call(
        "extension_filesystem_watch",
        &json!({ "ruleId": "backend-test", "path": folder }),
    )
    .map_err(|e| e.message)?;
    let shell = host::call(
        "extension_shell_create",
        &json!({ "options": { "shell": "/bin/sh", "cols": 80, "rows": 24 } }),
    )
    .map_err(|e| e.message)?;
    Ok(json!({ "watch": started, "shell": shell["sessionId"] }))
}

fn foreign(payload: &Value) -> Result<Value, String> {
    let table = payload["table"]
        .as_str()
        .ok_or("the payload needs a table")?;
    let rows = host::call(
        host::names::DATABASE_QUERY,
        &json!({ "sql": format!("SELECT * FROM \"{table}\""), "params": [] }),
    )
    .map_err(|e| e.message)?;
    Ok(json!({ "rows": rows["rows"].as_array().map_or(0, Vec::len) }))
}

fn pass_through(payload: &Value) -> Result<Value, String> {
    let method = payload["method"]
        .as_str()
        .ok_or("the payload needs a method")?;
    host::call(method, &payload["params"]).map_err(|e| e.message)
}

export!(Backend);
