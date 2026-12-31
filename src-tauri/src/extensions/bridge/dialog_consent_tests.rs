//! The confirmation dialog in the consent register (spec 126 T020).

use serde_json::{json, Value};

use crate::consent::{self, Decided};
use crate::extensions::bridge::dispatch::tests::setup;
use crate::extensions::bridge::methods::dialog_confirm;

#[test]
fn a_dialog_takes_one_answer_wherever_it_comes_from() {
    let s = setup();
    std::thread::scope(|scope| {
        let call = scope.spawn(|| {
            let params =
                json!({ "title": "Notes", "message": "Sure?", "confirmLabel": "Delete all" });
            dialog_confirm(&s.ctx, &params)
        });
        let asked = s
            .recorded
            .wait_for(|(name, _)| name == "extension-dialog-request");
        let id = asked["requestId"].as_str().unwrap().to_owned();
        let open = || consent::register().questions().iter().any(|q| q.id == id);
        let started = std::time::Instant::now();
        while !open() && started.elapsed() < std::time::Duration::from_secs(30) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(open(), "the dialog is a question in the register");
        let claim = consent::register()
            .questions()
            .into_iter()
            .find(|q| q.id == id)
            .and_then(|q| q.facts.claim);
        assert_eq!(claim.as_deref(), Some("Notes\nSure?\nDelete all"));

        assert_eq!(consent::register().decide(&id, true), Decided::Taken);

        assert_eq!(call.join().unwrap().unwrap(), Value::Bool(true));
        assert!(!s.ctx.host.resolve_dialog(&id, false));
        assert!(!open());
    });
}
