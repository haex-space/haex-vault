//! The confirmation dialog in the consent register (spec 126 T020).

use std::sync::mpsc;
use std::sync::Arc;

use crate::consent::{self, Decided};
use crate::extensions::host::ExtensionHost;

#[test]
fn a_dialog_takes_one_answer_wherever_it_comes_from() {
    let host = Arc::new(ExtensionHost::default());
    let (answer, waiting) = mpsc::channel();
    assert!(host.open_dialog("dialog-consent-1", "frame", answer));

    assert!(host.resolve_dialog("dialog-consent-1", true));
    assert!(!host.resolve_dialog("dialog-consent-1", false));

    assert_eq!(waiting.recv(), Ok(true));
    assert_eq!(
        consent::register().decide("dialog-consent-1", true),
        Decided::TooLate
    );
}
