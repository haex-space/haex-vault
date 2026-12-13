use std::sync::Arc;

use serde_json::json;

use super::{HostHarness, START_MS};
use crate::agent_host::host::commands::{Call, Handler, Received, Reply};
use crate::agent_host::host::store::{StoreError, Tx};
use crate::agent_host::protocol::envelope::{MessageType, Outcome};
use crate::agent_host::protocol::seal::{PeerKey, Seal};
use crate::agent_host::testing::fake_agent::Script;
use crate::agent_host::testing::test_seal::TestSeal;

#[test]
fn an_unusable_preferred_scratch_directory_falls_back_to_the_system_temp_directory() {
    let file = tempfile::NamedTempFile::new().expect("temporary file");
    let dir = super::scratch_dir_at(file.path());
    assert!(dir.path().is_dir());
    assert_ne!(dir.path().parent(), Some(file.path()));
}

struct Accept;

impl Handler for Accept {
    fn handle(&self, _tx: &Tx<'_>, _call: &Call<'_>) -> Result<Reply, StoreError> {
        Ok(Reply::Accepted(None))
    }
}

#[test]
fn a_command_from_a_controller_is_answered_and_the_result_opens_for_that_controller() {
    let mut rig = HostHarness::new([], 2, 3);
    rig.intake.register(MessageType::Stop, Arc::new(Accept));

    let received = rig.send_command(1, MessageType::Stop, Some("s"), json!({}));
    assert!(matches!(
        received,
        Received::Answered {
            outcome: Outcome::Accepted,
            result_seq: 1,
            ..
        }
    ));
    assert!(
        rig.results_for(0).is_empty(),
        "the other controller gets nothing"
    );
    let results = rig.results_for(1);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].message_type(), Some(MessageType::Result));
}

#[test]
fn the_rig_has_its_own_clock_store_relay_and_launcher() {
    let rig = HostHarness::new([Script::new().finish()], 1, 3);
    assert_eq!(rig.clock.now(), START_MS);
    assert_eq!(rig.store.time_high_water_ms().expect("mark"), 0);
    assert_eq!(rig.relay.stored_len(), 0);
    assert!(rig.launcher.specs().is_empty());
    assert_eq!(rig.controllers.len(), 1);
}

#[test]
fn a_command_that_is_not_on_the_list_of_the_host_is_not_allowed() {
    let rig = HostHarness::new([], 1, 3);
    // Controller keys are [1; 32] ...: a command sealed from another key is a stranger's.
    let outsider = TestSeal::new(PeerKey([0x55; 32]));
    let envelope = rig.command(MessageType::Stop, Some("s"), json!({}));
    let sealed = outsider
        .seal(
            &rig.host_key,
            &envelope.to_bytes().expect("bytes"),
            rig.clock.now(),
        )
        .expect("seal");
    assert!(matches!(
        rig.intake.receive(&sealed).expect("receive"),
        Received::Answered {
            outcome: Outcome::Refused,
            ..
        }
    ));
}
