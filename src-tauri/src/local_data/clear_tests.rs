//! The guard of every deletion (spec 112 R7, FR-006, SC-004): a protected kind is refused, an unknown
//! one is not found, and a clearable one passes with its scope. Nothing here changes data: `authorize`
//! runs before any deletion, so a refusal means no deletion code ran.

use super::clear::{authorize, Refusal};
use super::registry::{KindDef, KINDS};
use super::{Class, KindId, Scope};

fn protected() -> impl Iterator<Item = &'static KindDef> {
    KINDS.iter().filter(|def| def.class == Class::Protected)
}

#[test]
fn every_protected_kind_is_refused_as_protected() {
    for def in protected() {
        assert_eq!(
            authorize(def.id),
            Err(Refusal::Protected(def.id.to_owned())),
            "{}",
            def.id
        );
    }
}

#[test]
fn an_unknown_id_is_not_found() {
    for id in [
        "",
        "nope",
        "diagnostic-log ",
        "extension-data:",
        "extension-data:not-a-uuid",
    ] {
        assert_eq!(
            authorize(id),
            Err(Refusal::NotFound(id.to_owned())),
            "{id:?}"
        );
    }
}

#[test]
fn the_undeclared_data_of_an_extension_needs_the_acknowledgement() {
    let id = KindId::extension_data(uuid::Uuid::from_u128(7));
    assert_eq!(
        authorize(id.as_str()),
        Err(Refusal::NeedsAcknowledgement(id.as_str().to_owned()))
    );
}

#[test]
fn a_clearable_kind_passes_with_its_scope() {
    let models = authorize("models").expect("clearable");
    assert_eq!(models.scope, Scope::Shared);
    assert_eq!(models.kind.as_str(), "models");
    let log = authorize("diagnostic-log").expect("clearable");
    assert_eq!(log.scope, Scope::Vault);
}

#[test]
fn the_keys_the_chat_state_and_the_journals_are_among_the_protected() {
    for id in [
        "device-keys",
        "chat-ratchet",
        "migration-journals",
        "crdt-state",
        "installation",
        "other-files",
    ] {
        assert!(
            matches!(authorize(id), Err(Refusal::Protected(_))),
            "{id} must stay protected"
        );
    }
}
