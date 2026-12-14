use haex_crdt::{RefusalReason, Refused};
use uuid::Uuid;

use super::*;

fn refused(reason: RefusalReason, hlc: &str) -> Refused {
    Refused {
        origin: Uuid::from_u128(0x5ec),
        hlc: hlc.into(),
        scope: None,
        reason,
    }
}

#[test]
fn a_signature_refusal_is_a_warning_naming_the_group_and_the_sender() {
    crate::test_log::install();
    let groups = [
        refused(RefusalReason::Signature { change: Some(0) }, "9001/forged"),
        refused(RefusalReason::Limit, "9002/limit"),
    ];
    refused_groups(&groups, "device-security-log-test");

    let warnings = crate::test_log::at_least(log::Level::Warn);
    let origin = Uuid::from_u128(0x5ec);
    assert!(warnings.contains(&format!(
        "haex-security: sync: refused change group {origin} 9001/forged from device \
         device-security-log-test"
    )));
    assert!(
        !crate::test_log::all().contains("9002/limit"),
        "a limit is no security event"
    );
}
