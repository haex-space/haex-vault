use super::*;

const VAULT: [u8; 32] = [7; 32];

fn head() -> Head {
    Head {
        display_name: None,
        given_name: None,
        family_name: None,
        middle_name: None,
        name_prefix: None,
        name_suffix: None,
        nickname: None,
        organization: None,
        job_title: None,
        note: None,
    }
}

#[test]
fn the_name_parts_joined_by_spaces() {
    let head = Head {
        name_prefix: Some("Dr.".into()),
        given_name: Some("Ada".into()),
        middle_name: Some("King".into()),
        family_name: Some("Lovelace".into()),
        name_suffix: Some("Jr.".into()),
        ..head()
    };
    let (name, parts) = name_for(&head, Some(VAULT));
    assert_eq!(name, "Dr. Ada King Lovelace Jr.");
    assert_eq!(parts.given.as_deref(), Some("Ada"));
    assert_eq!(parts.suffix.as_deref(), Some("Jr."));
}

#[test]
fn parts_that_are_blank_are_left_out() {
    let head = Head {
        given_name: Some("  Ada ".into()),
        family_name: Some("   ".into()),
        ..head()
    };
    let (name, parts) = name_for(&head, None);
    assert_eq!(name, "Ada");
    assert_eq!(parts.family, None);
}

#[test]
fn without_name_parts_the_vault_gets_a_stable_readable_name() {
    let (name, parts) = name_for(&head(), Some(VAULT));
    assert_eq!(name, "Finch Eagle");
    assert_eq!(parts.given.as_deref(), Some("Finch"));
    assert_eq!(parts.family.as_deref(), Some("Eagle"));
}

#[test]
fn without_name_parts_and_without_a_vault_nothing() {
    assert_eq!(name_for(&head(), None).0, "");
}

#[test]
fn a_display_name_is_used_when_name_parts_are_missing() {
    let head = Head {
        display_name: Some("Ada".into()),
        nickname: Some("Countess".into()),
        organization: Some("Analytical Engines".into()),
        ..head()
    };
    assert_eq!(name_for(&head, None).0, "Ada");
    assert_eq!(name_for(&head, Some(VAULT)).0, "Ada");
}

#[test]
fn nickname_and_organization_are_not_name_fallbacks() {
    let head = Head {
        nickname: Some("Countess".into()),
        organization: Some("Analytical Engines".into()),
        ..head()
    };
    assert_eq!(name_for(&head, None).0, "");
    assert_eq!(name_for(&head, Some(VAULT)).0, "Finch Eagle");
}
