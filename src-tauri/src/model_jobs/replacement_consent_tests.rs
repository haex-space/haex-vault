//! The model question in the consent register (spec 126 T020).

use tokio::sync::oneshot;

use super::*;
use crate::consent::Decided;
use crate::model_jobs::destinations::ExtensionModelTransfer;

#[test]
fn a_no_declines_and_a_yes_needs_the_choice() {
    let pending = Arc::new(Mutex::new(Pending::default()));
    let (sender, mut receiver) = oneshot::channel();
    lock_or_recover(&pending).insert("replacement-consent-1".into(), sender);
    let request = ModelReplacementRequest {
        request_id: "replacement-consent-1".into(),
        extension_id: String::new(),
        display_name: "Notes".into(),
        failed_model: "small".into(),
        failed_was_default: true,
        outcome: "unusable".into(),
        reason: None,
        models: Vec::new(),
        transfer: ExtensionModelTransfer {
            kinds: Vec::new(),
            text_bytes: 0,
            image_count: 0,
            image_bytes: 0,
            earlier_result: false,
        },
    };
    let _question = enter(&pending, &request);

    assert_eq!(
        consent::register().decide("replacement-consent-1", true),
        Decided::Needs(Missing::Choice)
    );
    assert_eq!(
        consent::register().decide("replacement-consent-1", false),
        Decided::Taken
    );
    assert_eq!(receiver.try_recv(), Ok(None));
}
