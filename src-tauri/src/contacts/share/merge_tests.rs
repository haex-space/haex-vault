use super::*;
use crate::contacts::access::Caller;
use crate::contacts::model::{ContactPatch, ValueUpsert, ValuesPatch};
use crate::contacts::service::test_support::{
    card_vault, person, test_vault, value as input, TestVault,
};
use crate::contacts::share::envelope::ShareEnvelope;
use crate::contacts::share::model::{
    ContactShareChoice as Choice, ContactShareItemKind, ContactSharePreview,
};
use crate::contacts::share::test_support::{card, envelope, text, value, BEN, MARA};
use crate::storage::query::Query;

#[path = "merge_decisions_tests.rs"]
mod decisions;
#[path = "merge_fields_tests.rs"]
mod fields;
#[path = "merge_new_contacts_tests.rs"]
mod new_contacts;
#[path = "merge_newer_card_tests.rs"]
mod newer_card;
#[path = "merge_refusals_tests.rs"]
mod refusals;
#[path = "merge_replace_tests.rs"]
mod replace;

fn decision(item: u32, choice: Choice, value_id: Option<&str>) -> ContactShareDecision {
    ContactShareDecision {
        item,
        choice,
        value_id: value_id.map(str::to_owned),
    }
}

async fn contact(vault: &TestVault, id: &str) -> Contact {
    vault
        .service
        .get(&Caller::User, &[], id)
        .await
        .expect("get")
}

async fn anna(vault: &TestVault) -> String {
    vault
        .service
        .create(
            &Caller::User,
            &[],
            person("Anna", "Beck", vec![input("phone", "mobile", "0170 1111")]),
        )
        .await
        .expect("create")
        .id
}

/// Previews into `id` and accepts with `decisions`.
async fn read_in(
    vault: &TestVault,
    share: &str,
    id: &str,
    decisions: Vec<ContactShareDecision>,
) -> Result<Contact> {
    let target = ContactShareTarget::Contact { id: id.to_owned() };
    let seen = vault
        .service
        .share_preview(&Caller::User, share.to_owned(), Some(target.clone()))
        .await?;
    vault
        .service
        .share_accept(
            &Caller::User,
            share.to_owned(),
            target,
            decisions,
            seen.target_revision,
        )
        .await
}

async fn preview_into(vault: &TestVault, share: &str, id: &str) -> ContactSharePreview {
    vault
        .service
        .share_preview(
            &Caller::User,
            share.to_owned(),
            Some(ContactShareTarget::Contact { id: id.to_owned() }),
        )
        .await
        .expect("preview")
}

fn values_of(contact: &Contact) -> Vec<(String, String)> {
    contact
        .values
        .iter()
        .map(|v| (v.kind.clone(), v.value.clone()))
        .collect()
}

fn card_rows(vault: &TestVault) -> i64 {
    vault
        .db
        .read_blocking(|q| {
            Ok(
                q.query_row("SELECT COUNT(*) FROM haex_contacts_cards", &[], |r| {
                    r.get::<_, i64>(0)
                })?
                .unwrap_or(0),
            )
        })
        .expect("count")
}

fn card_without_name() -> String {
    let mut card = card(&BEN, &[1], &[], 1_760_000_000).card;
    card.name.clear();
    let card = crate::contacts::card::format::sign_with(card, &BEN, None)
        .expect("sign nameless card")
        .0;
    let mut shared = ShareEnvelope::new(crate::contacts::card::received::npub(&card.card.vault));
    shared.values = vec![value("email", "work", "ben@example.org")];
    shared.card = Some(card.bytes);
    text(&shared)
}
