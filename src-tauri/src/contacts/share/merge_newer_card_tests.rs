//! A later card that changes how known devices are reached is offered and kept (specs 056, 060).

use super::*;
use crate::contacts::card::format::{self, ContactCard, SignedCard};
use crate::contacts::card::received;
use crate::contacts::share::test_support::vault_of;

fn resigned(change: impl FnOnce(&mut ContactCard)) -> SignedCard {
    let mut card = card(&BEN, &[1, 2], &[], 1_760_000_100).card;
    change(&mut card);
    format::sign_with(card, &BEN, None).expect("sign").0
}

async fn addresses_state(vault: &TestVault, share: &str, id: &str) -> (ContactShareState, u32) {
    let item = preview_into(vault, share, id)
        .await
        .items
        .into_iter()
        .find(|item| item.item == ContactShareItemKind::HaexAddresses)
        .expect("HaexVault");
    let updated = u32::from(item.addresses.expect("addresses").updated);
    (item.state, updated)
}

async fn accept(vault: &TestVault, card: &SignedCard, id: &str) {
    let share = text(&envelope(vec![], Some(card)));
    read_in(vault, &share, id, vec![]).await.expect("accept");
}

fn relays(vault: &TestVault) -> Vec<Option<String>> {
    vault
        .db
        .read_blocking(|q| Ok(received::addresses(q, &vault_of(&BEN))?))
        .expect("addresses")
        .devices
        .into_iter()
        .map(|device| device.iroh_relay)
        .collect()
}

#[tokio::test]
async fn a_later_card_with_a_moved_or_removed_device_is_kept_next_to_the_older_one() {
    let vault = test_vault();
    let first = card(&BEN, &[1, 2], &[], 1_760_000_000);
    let id = vault
        .service
        .accept_defaults(first.text(), None)
        .await
        .expect("accept")
        .id;

    // The same addresses signed again are nothing to ask about.
    let again = text(&envelope(vec![], Some(&resigned(|_| {}))));
    assert_eq!(
        addresses_state(&vault, &again, &id).await,
        (ContactShareState::Same, 0)
    );

    // Relays left out by the sender are no change and take nothing away.
    let deselected = resigned(|card| {
        for device in &mut card.devices {
            device.iroh_relay = None;
        }
    });
    let share = text(&envelope(vec![], Some(&deselected)));
    assert_eq!(
        addresses_state(&vault, &share, &id).await,
        (ContactShareState::Same, 0)
    );

    let moved = "https://moved.example.org/".to_owned();
    let relay = moved.clone();
    let newer = resigned(|card| card.devices[0].iroh_relay = Some(relay));
    let share = text(&envelope(vec![], Some(&newer)));
    assert_eq!(
        addresses_state(&vault, &share, &id).await,
        (ContactShareState::New, 1)
    );
    accept(&vault, &newer, &id).await;
    assert_eq!(card_rows(&vault), 2);
    assert_eq!(relays(&vault)[0].as_ref(), Some(&moved));
    assert_eq!(
        addresses_state(&vault, &share, &id).await,
        (ContactShareState::Same, 0)
    );

    let removed = resigned(|card| {
        card.issued_at += 100;
        card.list_generation = 2;
        card.devices.truncate(1);
    });
    accept(&vault, &removed, &id).await;
    assert_eq!(card_rows(&vault), 3);
    let newest = vault
        .db
        .read_blocking(|q| Ok(received::stored(q, &vault_of(&BEN))?))
        .expect("read")
        .expect("card")
        .1;
    assert_eq!(newest.card.list_generation, 2);
}

#[tokio::test]
async fn a_relay_left_out_by_a_later_card_stays() {
    let vault = test_vault();
    let first = card(&BEN, &[1, 2], &[], 1_760_000_000);
    let id = vault
        .service
        .accept_defaults(first.text(), None)
        .await
        .expect("accept")
        .id;
    let before = relays(&vault);
    let without = resigned(|card| {
        card.list_generation = 2;
        for device in &mut card.devices {
            device.iroh_relay = None;
        }
    });
    accept(&vault, &without, &id).await;
    assert_eq!(card_rows(&vault), 2);
    assert_eq!(relays(&vault), before);
}
