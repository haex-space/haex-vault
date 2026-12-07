//! Which callers and grants cover which actions on password entries.

use super::*;

// Z1: the user needs no grant.
#[test]
fn the_user_may_do_everything_without_a_grant() {
    let user = Caller::User;
    let tags = names(&["a"]);
    assert_eq!(authorize_list(&user, &[]), Ok(ListView::Items(Scope::All)));
    assert_eq!(authorize_read(&user, &[], &item(&tags)), Ok(()));
    assert_eq!(authorize_create(&user, &[], &names(&[])), Ok(()));
    assert_eq!(
        authorize_update(&user, &[], &item(&tags), Some(&names(&["x", "y"]))),
        Ok(names(&["x", "y"]))
    );
    assert_eq!(authorize_delete(&user, &[], &item(&tags)), Ok(()));
    assert_eq!(authorize_read(&user, &[], &trashed(&tags)), Ok(()));
    assert_eq!(
        authorize_unassigned(&user, &[], GrantAction::ReadWrite),
        Ok(())
    );
    assert_eq!(require_user(&user), Ok(()));
}

// Z2: the built-in agent gets the agent headers and nothing else, whatever the grants say.
#[test]
fn the_built_in_agent_gets_only_the_agent_headers() {
    let agent = Caller::BuiltinAgent;
    let everything = [write(&["*"])];
    let tags = names(&["s3"]);
    assert_eq!(authorize_list(&agent, &[]), Ok(ListView::Agent));
    assert_eq!(authorize_list(&agent, &everything), Ok(ListView::Agent));
    assert_eq!(
        authorize_read(&agent, &everything, &item(&tags)),
        Err(Denied::Forbidden)
    );
    assert_eq!(
        authorize_create(&agent, &everything, &tags),
        Err(Denied::Forbidden)
    );
    assert_eq!(
        authorize_update(&agent, &everything, &item(&tags), None),
        Err(Denied::Forbidden)
    );
    assert_eq!(
        authorize_delete(&agent, &everything, &item(&tags)),
        Err(Denied::Forbidden)
    );
    assert_eq!(
        authorize_unassigned(&agent, &everything, GrantAction::Read),
        Err(Denied::Forbidden)
    );
    assert_eq!(require_user(&agent), Err(Denied::Forbidden));
}

// Z3: no matching grant of the asked kind is `Forbidden`.
#[test]
fn without_a_grant_of_the_asked_kind_everything_is_forbidden() {
    for caller in outside_callers() {
        let tags = names(&["s3"]);
        assert_eq!(authorize_list(&caller, &[]), Err(Denied::Forbidden));
        assert_eq!(
            authorize_read(&caller, &[], &item(&tags)),
            Err(Denied::Forbidden)
        );
        // A read grant does not write.
        let reading = [read(&["s3"])];
        assert_eq!(
            authorize_create(&caller, &reading, &tags),
            Err(Denied::Forbidden)
        );
        assert_eq!(
            authorize_update(&caller, &reading, &item(&tags), None),
            Err(Denied::Forbidden)
        );
        assert_eq!(
            authorize_delete(&caller, &reading, &item(&tags)),
            Err(Denied::Forbidden)
        );
    }
}

// Z4, Z5: a read grant for one tag shows and reads only the items that carry it.
#[test]
fn a_read_grant_for_a_tag_covers_the_items_with_that_tag() {
    for caller in outside_callers() {
        let grants = [read(&["s3"])];
        assert_eq!(
            authorize_list(&caller, &grants),
            Ok(ListView::Items(Scope::tags(["s3"])))
        );
        let with = names(&["s3", "bank"]);
        let without = names(&["bank"]);
        assert_eq!(authorize_read(&caller, &grants, &item(&with)), Ok(()));
        assert_eq!(
            authorize_read(&caller, &grants, &item(&without)),
            Err(Denied::NotFound),
            "an item outside the scope is indistinguishable from a missing one"
        );
        assert_eq!(
            authorize_read(&caller, &grants, &item(&names(&[]))),
            Err(Denied::NotFound)
        );
    }
}

#[test]
fn tag_comparison_goes_through_fold() {
    let caller = Caller::Extension {
        id: "ext".to_string(),
    };
    let grants = [read(&["S3"])];
    assert_eq!(
        authorize_read(&caller, &grants, &item(&names(&["s3 "]))),
        Ok(())
    );
    // A decomposed and a precomposed umlaut are one tag.
    let grants = [read(&["m\u{fc}ller"])];
    assert_eq!(
        authorize_read(&caller, &grants, &item(&names(&["mu\u{308}ller"]))),
        Ok(())
    );
}

#[test]
fn read_write_covers_read_and_grants_union() {
    let caller = Caller::ExternalAgent {
        id: "a".to_string(),
    };
    let s3 = names(&["s3"]);
    let bank = names(&["bank"]);
    // ReadWrite covers Read.
    let grants = [write(&["s3"])];
    assert_eq!(authorize_read(&caller, &grants, &item(&s3)), Ok(()));
    // Two grants: the scope of each kind is the union of the grants that cover it.
    let grants = [read(&["s3"]), write(&["bank"])];
    assert_eq!(authorize_read(&caller, &grants, &item(&s3)), Ok(()));
    assert_eq!(authorize_read(&caller, &grants, &item(&bank)), Ok(()));
    assert_eq!(
        authorize_list(&caller, &grants),
        Ok(ListView::Items(Scope::tags(["s3", "bank"])))
    );
    assert_eq!(authorize_delete(&caller, &grants, &item(&bank)), Ok(()));
    assert_eq!(
        authorize_delete(&caller, &grants, &item(&s3)),
        Err(Denied::NotFound),
        "s3 is readable but not writable"
    );
}

#[test]
fn a_star_grant_covers_everything() {
    let caller = Caller::Internal { feature: "t" };
    let grants = [write(&["*"])];
    assert_eq!(
        authorize_list(&caller, &grants),
        Ok(ListView::Items(Scope::All))
    );
    assert_eq!(authorize_read(&caller, &grants, &item(&names(&[]))), Ok(()));
    assert_eq!(authorize_create(&caller, &grants, &names(&[])), Ok(()));
    let all = [Grant::new(GrantAction::Read, Scope::All), write(&["s3"])];
    assert_eq!(
        authorize_list(&caller, &all),
        Ok(ListView::Items(Scope::All)),
        "one grant for all makes the whole scope all"
    );
}
