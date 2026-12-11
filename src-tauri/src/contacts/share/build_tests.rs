use super::*;
use crate::contacts::access::Caller;
use crate::contacts::model::{ContactPatch, ValueUpsert, ValuesPatch};
use crate::contacts::service::test_support::{card_vault, person, test_vault, value, TestVault};
use crate::contacts::share::envelope::{decode, Decoded, QR_MAX};
use crate::patch::Patch;
use crate::sync::test_support::Member;

#[path = "build_foreign_cards_tests.rs"]
mod foreign_cards;
#[path = "build_own_card_tests.rs"]
mod own_card_text;
#[path = "build_selection_tests.rs"]
mod selection;
#[path = "build_size_limits_tests.rs"]
mod size_limits;

/// The vault that reads a share: not the one that made it, so a card in it is not "its own".
const READER: [u8; 32] = [3; 32];

fn everything(options: &ContactShareOptions) -> ContactShareSelection {
    ContactShareSelection {
        values: options.rows.iter().map(|row| row.id.clone()).collect(),
        display_name: options.head.display_name.is_some(),
        nickname: options.head.nickname.is_some(),
        organization: options.head.organization.is_some(),
        job_title: options.head.job_title.is_some(),
        note: options.head.note.is_some(),
        haex: match &options.haex {
            ContactShareHaex::None => ContactShareHaexChoice::None,
            ContactShareHaex::Card { .. } => ContactShareHaexChoice::Card,
            ContactShareHaex::Own {
                devices,
                relays,
                iroh_relays,
                ..
            } => ContactShareHaexChoice::Own {
                devices: devices
                    .iter()
                    .map(|device| device.device_pubkey.clone())
                    .collect(),
                relays: relays.clone(),
                iroh_relays: iroh_relays.clone(),
            },
        },
    }
}

fn nothing() -> ContactShareSelection {
    ContactShareSelection {
        values: vec![],
        display_name: false,
        nickname: false,
        organization: false,
        job_title: false,
        note: false,
        haex: ContactShareHaexChoice::None,
    }
}

async fn options_of(vault: &TestVault, id: &str) -> ContactShareOptions {
    vault
        .service
        .share_options(&Caller::User, id.to_owned())
        .await
        .expect("options")
}

async fn share(
    vault: &TestVault,
    id: &str,
    selection: ContactShareSelection,
) -> Result<ContactShareOutput> {
    vault
        .service
        .share_build(&Caller::User, id.to_owned(), selection)
        .await
}

fn read(output: &ContactShareOutput) -> Decoded {
    decode(&output.link, &READER).expect("a valid share")
}

/// Anna with phone, e-mail, birthday, organization and note.
async fn anna(vault: &TestVault) -> String {
    let mut input = person(
        "Anna",
        "Beck",
        vec![
            value("phone", "mobile", "0170 1234567"),
            value("email", "home", "anna@example.org"),
            value("event", "birthday", r#"{"date":"1990-05-17"}"#),
        ],
    );
    input.head.organization = Some("Beck GmbH".to_owned());
    input.head.note = Some("Kennengelernt auf der Messe".to_owned());
    vault
        .service
        .create(&Caller::User, &[], input)
        .await
        .expect("create")
        .id
}

// --- Another contact's confirmed addresses (spec 060 US3) ---

/// Ben's card text from a vault of his own, and his vault key.
async fn bens_card() -> (TestVault, String) {
    let ben = card_vault();
    ben.db
        .write_blocking(|tx| own_card::refresh(tx).map_err(haex_crdt::Error::from))
        .expect("refresh");
    let text = ben
        .db
        .read_blocking(|q| own_card::stored_text(q).map_err(haex_crdt::Error::from))
        .expect("read")
        .expect("a card");
    (ben, text)
}
