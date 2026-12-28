//! Several `passwords` rows of one profile (spec 083: two devices chose at once).

use super::grant_rows::{rights_of, GrantRow};
use super::grants::{PasswordLevel, PasswordRights};

fn row(key: &str, level: &str, tags: Option<&str>) -> GrantRow {
    GrantRow {
        group: "passwords".into(),
        key: key.into(),
        level: level.into(),
        tags: tags.map(str::to_owned),
    }
}

/// The right of both rows, checked to be the same in both orders.
fn both(first: GrantRow, second: GrantRow) -> Option<PasswordRights> {
    let one = rights_of([first.clone(), second.clone()]).passwords;
    assert_eq!(one, rights_of([second, first]).passwords);
    one
}

#[test]
fn what_both_rows_give_applies() {
    let right = both(
        row("web", "read_write", Some(r#"["web","mail"]"#)),
        row("", "read", None),
    )
    .expect("a right");
    assert_eq!(right.level, PasswordLevel::Read);
    assert_eq!(right.tags, Some(vec!["web".into(), "mail".into()]));
    assert_eq!(right.default_tag.as_deref(), Some("web"));

    let right = both(
        row("web", "read_write", Some(r#"["web","mail"]"#)),
        row("bank", "read_write", Some(r#"["Mail","bank"]"#)),
    )
    .expect("a right");
    assert_eq!(right.level, PasswordLevel::ReadWrite);
    assert_eq!(right.tags, Some(vec!["Mail".into()]));
    assert_eq!(right.default_tag.as_deref(), Some("Mail"));
}

#[test]
fn rows_with_nothing_in_common_or_an_unreadable_row_give_nothing() {
    assert_eq!(
        both(
            row("a", "read", Some(r#"["a"]"#)),
            row("b", "read", Some(r#"["b"]"#))
        ),
        None
    );
    assert_eq!(
        both(row("", "read", None), row("x", "everything", None)),
        None
    );
}

#[test]
fn the_default_tag_uses_the_spelling_in_the_intersection() {
    let right = both(
        row("A", "read_write", Some(r#"["A","Mail"]"#)),
        row("MAIL", "read_write", Some(r#"["MAIL"]"#)),
    )
    .expect("a right");
    assert_eq!(right.tags, Some(vec!["Mail".into()]));
    assert_eq!(right.default_tag.as_deref(), Some("Mail"));
}
