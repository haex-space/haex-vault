//! Writes within a scope, deleting, and entries that are trashed or owned.

use super::*;

// Spec 017, FR-017: a denied tag hides its entries from a grant for all, unless the entry also
// carries a granted tag.
#[test]
fn a_scope_for_all_but_denied_tags_yields_to_a_granted_tag() {
    let caller = Caller::Extension {
        id: "ext-1".to_string(),
    };
    let grants = [
        Grant::new(GrantAction::ReadWrite, Scope::all_except(["Private"])),
        read(&["bank"]),
    ];
    for (tags, visible) in [
        (&[][..], true),
        (&["other"][..], true),
        (&["private"][..], false),
        (&["private", "other"][..], false),
        (&["private", "bank"][..], true),
    ] {
        let tags = names(tags);
        assert_eq!(
            authorize_read(&caller, &grants, &item(&tags)).is_ok(),
            visible,
            "{tags:?}"
        );
    }
    assert_eq!(authorize_create(&caller, &grants, &names(&[])), Ok(()));
    assert_eq!(
        authorize_create(&caller, &grants, &names(&["other", "PRIVATE"])),
        Err(Denied::Forbidden)
    );
    assert_eq!(
        authorize_update(
            &caller,
            &grants,
            &item(&names(&["other"])),
            Some(&names(&["private"]))
        ),
        Err(Denied::Forbidden),
        "a denied tag cannot be added"
    );
    assert_eq!(
        authorize_update(
            &caller,
            &grants,
            &item(&names(&["other"])),
            Some(&names(&[]))
        ),
        Ok(names(&[])),
        "an entry without tags stays in a scope for all"
    );
    assert_eq!(
        authorize_unassigned(&caller, &grants, GrantAction::Read),
        Ok(())
    );
    assert_eq!(Scope::all_except(Vec::<String>::new()), Scope::All);
}

// Z6: create with a tag scope.
#[test]
fn create_needs_tags_of_the_scope_and_only_those() {
    for caller in outside_callers() {
        let grants = [write(&["s3"])];
        assert_eq!(authorize_create(&caller, &grants, &names(&["s3"])), Ok(()));
        assert_eq!(authorize_create(&caller, &grants, &names(&["S3"])), Ok(()));
        assert_eq!(
            authorize_create(&caller, &grants, &names(&["s3", "other"])),
            Err(Denied::Forbidden)
        );
        assert_eq!(
            authorize_create(&caller, &grants, &names(&["other"])),
            Err(Denied::Forbidden)
        );
        assert_eq!(
            authorize_create(&caller, &grants, &names(&[])),
            Err(Denied::Forbidden)
        );
        let all = [write(&["*"])];
        assert_eq!(authorize_create(&caller, &all, &names(&[])), Ok(()));
    }
}

// Z7, Z12: update keeps tags outside the scope and never adds one.
#[test]
fn update_keeps_the_tags_outside_the_scope() {
    for caller in outside_callers() {
        let grants = [write(&["s3"])];
        let tags = names(&["s3", "bank"]);
        // No tag list sent: nothing changes.
        assert_eq!(
            authorize_update(&caller, &grants, &item(&tags), None),
            Ok(tags.clone())
        );
        // Only the in-scope tag sent: the out-of-scope tag stays.
        assert_eq!(
            authorize_update(&caller, &grants, &item(&tags), Some(&names(&["s3"]))),
            Ok(names(&["bank", "s3"]))
        );
        // Sending the existing out-of-scope tag again is not adding it.
        assert_eq!(
            authorize_update(
                &caller,
                &grants,
                &item(&tags),
                Some(&names(&["s3", "bank"]))
            ),
            Ok(names(&["bank", "s3"]))
        );
        // A new tag outside the scope would lift the item into another caller's scope.
        assert_eq!(
            authorize_update(
                &caller,
                &grants,
                &item(&tags),
                Some(&names(&["s3", "other"]))
            ),
            Err(Denied::Forbidden)
        );
        // Removing the last in-scope tag would write the item out of the scope.
        assert_eq!(
            authorize_update(&caller, &grants, &item(&tags), Some(&names(&["bank"]))),
            Err(Denied::Forbidden)
        );
        assert_eq!(
            authorize_update(&caller, &grants, &item(&tags), Some(&names(&[]))),
            Err(Denied::Forbidden)
        );
        // An item outside the scope is not there.
        assert_eq!(
            authorize_update(&caller, &grants, &item(&names(&["bank"])), None),
            Err(Denied::NotFound)
        );
    }
}

#[test]
fn update_with_a_scope_for_all_replaces_the_tags() {
    let caller = Caller::Extension {
        id: "e".to_string(),
    };
    let grants = [write(&["*"])];
    let tags = names(&["a", "b"]);
    assert_eq!(
        authorize_update(&caller, &grants, &item(&tags), Some(&names(&["c"]))),
        Ok(names(&["c"]))
    );
    assert_eq!(
        authorize_update(&caller, &grants, &item(&tags), Some(&names(&[]))),
        Ok(names(&[]))
    );
}

// Z8: delete needs a write grant and an item in the scope.
#[test]
fn delete_needs_a_write_grant_and_an_item_in_the_scope() {
    for caller in outside_callers() {
        let tags = names(&["s3"]);
        assert_eq!(
            authorize_delete(&caller, &[read(&["s3"])], &item(&tags)),
            Err(Denied::Forbidden)
        );
        assert_eq!(
            authorize_delete(&caller, &[write(&["s3"])], &item(&tags)),
            Ok(())
        );
        assert_eq!(
            authorize_delete(&caller, &[write(&["bank"])], &item(&tags)),
            Err(Denied::NotFound)
        );
    }
}

// Z13: an entry in the trash does not exist for a caller from outside; Z3 comes first.
#[test]
fn an_entry_in_the_trash_does_not_exist_for_callers_from_outside() {
    for caller in outside_callers() {
        let tags = names(&["s3"]);
        for grants in [
            vec![read(&["s3"])],
            vec![write(&["s3"])],
            vec![write(&["*"])],
        ] {
            assert_eq!(
                authorize_read(&caller, &grants, &trashed(&tags)),
                Err(Denied::NotFound)
            );
            let can_write = grants[0].action == GrantAction::ReadWrite;
            let denied = if can_write {
                Denied::NotFound
            } else {
                Denied::Forbidden
            };
            assert_eq!(
                authorize_update(&caller, &grants, &trashed(&tags), None),
                Err(denied)
            );
            assert_eq!(
                authorize_delete(&caller, &grants, &trashed(&tags)),
                Err(denied)
            );
        }
        // Without a grant of the asked kind the answer is `Forbidden`, trash or not.
        assert_eq!(
            authorize_read(&caller, &[], &trashed(&tags)),
            Err(Denied::Forbidden)
        );
        assert_eq!(
            authorize_delete(&caller, &[], &trashed(&tags)),
            Err(Denied::Forbidden)
        );
    }
}

// Z9: a passkey without an entry belongs to no tag scope.
#[test]
fn an_item_less_record_is_covered_only_by_a_grant_for_all() {
    for caller in outside_callers() {
        assert_eq!(
            authorize_unassigned(&caller, &[], GrantAction::Read),
            Err(Denied::Forbidden)
        );
        assert_eq!(
            authorize_unassigned(&caller, &[read(&["s3"])], GrantAction::Read),
            Err(Denied::NotFound)
        );
        assert_eq!(
            authorize_unassigned(&caller, &[read(&["*"])], GrantAction::Read),
            Ok(())
        );
        assert_eq!(
            authorize_unassigned(&caller, &[read(&["*"])], GrantAction::ReadWrite),
            Err(Denied::Forbidden),
            "a read grant does not write"
        );
    }
}

// Z11: everything beyond the five item methods is for the user alone.
#[test]
fn everything_beyond_the_item_methods_is_for_the_user_only() {
    for caller in outside_callers() {
        assert_eq!(require_user(&caller), Err(Denied::Forbidden));
    }
    assert_eq!(require_user(&Caller::BuiltinAgent), Err(Denied::Forbidden));
    assert_eq!(require_user(&Caller::User), Ok(()));
}

// Z14 (spec 038): an entry that belongs to a haex-vault function exists only for the user and that
// function, whatever the grants say.
#[test]
fn an_owned_entry_exists_only_for_the_user_and_its_owner() {
    let tags = names(&["s3"]);
    let entry = owned(&tags, "storage");
    let all = [Grant::new(GrantAction::ReadWrite, Scope::All)];
    let mut strangers = outside_callers();
    strangers.retain(|c| *c != Caller::Internal { feature: "test" });
    strangers.push(Caller::Internal { feature: "other" });
    for caller in &strangers {
        assert_eq!(
            authorize_read(caller, &all, &entry),
            Err(Denied::NotFound),
            "{caller:?}"
        );
        assert_eq!(
            authorize_update(caller, &all, &entry, None),
            Err(Denied::NotFound),
            "{caller:?}"
        );
        assert_eq!(
            authorize_delete(caller, &all, &entry),
            Err(Denied::NotFound),
            "{caller:?}"
        );
        assert_eq!(
            authorize_read(caller, &[], &entry),
            Err(Denied::Forbidden),
            "without a grant Z3 answers first: {caller:?}"
        );
        assert!(!sees_owned(caller, Some("storage")), "{caller:?}");
        assert!(sees_owned(caller, None), "{caller:?}");
    }
    let owner = Caller::Internal { feature: "storage" };
    assert_eq!(authorize_read(&owner, &all, &entry), Ok(()));
    assert_eq!(authorize_delete(&owner, &all, &entry), Ok(()));
    assert_eq!(authorize_read(&Caller::User, &[], &entry), Ok(()));
    assert!(sees_owned(&Caller::User, Some("storage")));
    assert!(sees_owned(&owner, Some("storage")));
    assert!(!sees_owned(&Caller::BuiltinAgent, Some("storage")));
}
