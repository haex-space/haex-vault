//! What an extension creates or renames gets a name that works on every system; what is there
//! already stays reachable.

use serde_json::json;

use super::{call, code, setup};

#[test]
fn an_extension_creates_only_names_that_work_everywhere() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    s.grant(&ctx, "readWrite", &s.root);
    let at = |name: &str| s.root.join(name).to_string_lossy().into_owned();
    std::fs::write(s.root.join("gut.txt"), "a").unwrap();
    let refused = code(call(
        &ctx,
        "extension_filesystem_mkdir",
        &json!({ "path": at("CON/neu") }),
    ));
    for (command, params) in [
        (
            "extension_filesystem_write_file",
            json!({ "path": at("NUL.txt"), "data": "" }),
        ),
        (
            "extension_filesystem_rename",
            json!({ "from": at("gut.txt"), "to": at("ende.") }),
        ),
        (
            "extension_filesystem_copy",
            json!({ "from": at("gut.txt"), "to": at("aux") }),
        ),
    ] {
        assert_eq!(code(call(&ctx, command, &params)), refused, "{command}");
    }
    assert!(!s.root.join("CON").exists());
    assert!(!s.root.join("ende.").exists());
    assert!(s.root.join("gut.txt").exists());
}

// Windows cannot hold such a name, so there is nothing to keep there.
#[cfg(unix)]
#[test]
fn an_odd_name_that_is_there_can_be_written_renamed_and_removed() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    s.grant(&ctx, "readWrite", &s.root);
    let at = |name: &str| s.root.join(name).to_string_lossy().into_owned();
    std::fs::write(s.root.join("a:b.txt"), "a").unwrap();
    for (command, params) in [
        (
            "extension_filesystem_write_file",
            json!({ "path": at("a:b.txt"), "data": "" }),
        ),
        (
            "extension_filesystem_rename",
            json!({ "from": at("a:b.txt"), "to": at("ab.txt") }),
        ),
        (
            "extension_filesystem_remove",
            json!({ "path": at("ab.txt") }),
        ),
    ] {
        call(&ctx, command, &params).expect(command);
    }
}
