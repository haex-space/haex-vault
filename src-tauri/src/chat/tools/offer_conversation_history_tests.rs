//! Which earlier messages of a conversation the offer takes into account.

use super::*;

#[test]
fn the_earlier_messages_are_the_users_before_the_current_one_oldest_first() {
    assert!(earlier_user_messages(&[]).is_empty());
    assert!(earlier_user_messages(&["only"]).is_empty());
    assert_eq!(
        earlier_user_messages(&["one", "two", "current"]),
        vec!["one".to_owned(), "two".to_owned()]
    );
}

#[test]
fn a_long_conversation_keeps_the_newest_messages_whole_up_to_the_limit() {
    let old = "a".repeat(4000);
    let newer = "b".repeat(4000);
    let kept = earlier_user_messages(&[old.as_str(), newer.as_str(), "current"]);
    // 4000 fits, 8000 does not: the older one is left out whole.
    assert_eq!(kept, vec![newer]);
}
