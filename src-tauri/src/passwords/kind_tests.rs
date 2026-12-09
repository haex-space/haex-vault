use super::*;

#[test]
fn an_unknown_type_is_carried_not_defaulted() {
    assert_eq!(EntryType::parse("login"), EntryType::Login);
    assert_eq!(EntryType::parse(""), EntryType::Login);
    assert_eq!(EntryType::parse("pass"), EntryType::Pass);
    let newer = EntryType::parse("payment_card");
    assert_eq!(newer, EntryType::Unknown("payment_card".into()));
    assert_eq!(newer.as_text(), "payment_card");
    assert!(!newer.is_login() && !newer.is_pass());
    assert_eq!(serde_json::to_string(&newer).unwrap(), "\"payment_card\"");
    assert_eq!(
        serde_json::from_str::<EntryType>("\"pass\"").unwrap(),
        EntryType::Pass
    );
}

#[test]
fn the_filters_admit_what_they_name() {
    let unknown = EntryType::Unknown("x".into());
    assert!(Kinds::Logins.admits(&EntryType::Login));
    assert!(!Kinds::Logins.admits(&EntryType::Pass));
    assert!(!Kinds::Logins.admits(&unknown));
    assert!(Kinds::Passes.admits(&EntryType::Pass));
    assert!(!Kinds::Passes.admits(&EntryType::Login));
    assert!(Kinds::Any.admits(&unknown));
}
