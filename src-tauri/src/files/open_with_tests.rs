use super::{expand_env, split_command};

#[test]
fn expands_known_environment_variables_only() {
    let lookup = |name: &str| (name == "SystemRoot").then(|| "C:\\Windows".to_string());
    assert_eq!(
        expand_env("%SystemRoot%\\system32\\NOTEPAD.EXE", lookup),
        "C:\\Windows\\system32\\NOTEPAD.EXE"
    );
    assert_eq!(expand_env("%1", lookup), "%1");
    assert_eq!(expand_env("100%", lookup), "100%");
}

#[test]
fn splits_quoted_words() {
    assert_eq!(
        split_command(r#"code --new "a b" %F"#, false),
        ["code", "--new", "a b", "%F"]
    );
    assert_eq!(
        split_command(r#""C:\Program Files\App\app.exe" "%1""#, true),
        [r"C:\Program Files\App\app.exe", "%1"]
    );
}
