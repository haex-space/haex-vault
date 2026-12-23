//! Asking one device of a contact (spec 125 research R5): it answers, it ends the connection because
//! it serves this vault nothing, or it is not reached. These three have different texts on a card.

use crate::files::peer::contact_tests::{contact_of, links_of};
use crate::files::peer::contacts::{query_device, Asked};
use crate::files::peer::test_support::{store_card, Device};
use crate::files::share::{FileShareItemKind, FileShareLevel};
use crate::sync::keys::hex;
use crate::sync::test_support::Member;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_device_that_answers_refuses_or_is_unknown_is_told_apart() {
    let anna = Device::of(Member::genesis()).await;
    let ben = Device::of(Member::genesis()).await;
    store_card(&anna, &ben).await;
    store_card(&ben, &anna).await;
    let film = anna.write("Filme/Urlaub.mp4", b"mp4");
    let share = anna.share(&film, FileShareItemKind::File, "Urlaub.mp4");
    let links = links_of(&ben, &anna).await;
    let contact = contact_of(&anna, &ben).await;
    let endpoint = hex(&anna.member.keys.endpoint_id);

    let asked = query_device(&ben.db, &links, &contact, &endpoint).await;
    assert_eq!(asked, Ok(Asked::Refused), "nothing is shared with Ben yet");

    anna.grant(&share, ben.member.vault, FileShareLevel::Read);
    let asked = query_device(&ben.db, &links, &contact, &endpoint).await;
    assert_eq!(asked, Ok(Asked::Answered));

    let asked = query_device(&ben.db, &links, &contact, &"0".repeat(64)).await;
    assert_eq!(asked, Ok(Asked::Unreached), "no card names this device");
}
