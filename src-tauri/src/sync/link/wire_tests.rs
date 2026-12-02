use super::*;

fn round_trip(message: &LinkMessage) -> LinkMessage {
    let bytes = postcard::to_allocvec(message).expect("encode");
    postcard::from_bytes(&bytes).expect("decode")
}

#[test]
fn the_plan_and_an_acknowledgement_survive_a_round_trip() {
    let plan = LinkMessage::Plan {
        total: 480_000_000,
        link_id: [7; 32],
    };
    assert_eq!(round_trip(&plan), plan);
    let applied = LinkMessage::Applied {
        done: 4_194_304,
        page_done: true,
    };
    assert_eq!(round_trip(&applied), applied);
    let receipt = LinkMessage::AppliedAck { done: 4_194_304 };
    assert_eq!(round_trip(&receipt), receipt);
}

/// The two messages are told apart on the wire, and a frame of one is no frame of the other.
#[test]
fn an_acknowledgement_does_not_read_as_a_plan() {
    let applied = postcard::to_allocvec(&LinkMessage::Applied {
        done: 1,
        page_done: true,
    })
    .expect("encode");
    assert!(!matches!(
        postcard::from_bytes::<LinkMessage>(&applied),
        Ok(LinkMessage::Plan { .. })
    ));
    let plan = postcard::to_allocvec(&LinkMessage::Plan {
        total: 1,
        link_id: [0; 32],
    })
    .expect("encode");
    assert!(!matches!(
        postcard::from_bytes::<LinkMessage>(&plan),
        Ok(LinkMessage::Applied { .. })
    ));
}
