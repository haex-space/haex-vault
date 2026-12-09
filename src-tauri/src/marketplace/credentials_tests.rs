//! The login entry of a marketplace (spec 069 T057): the three states, the headers an entry
//! makes, what the form creates, what it leaves alone, what the password manager warns about, and
//! how a row becomes a source with or without its login.

use std::sync::Arc;

use super::*;
use crate::marketplace::catalog::Source;
use crate::marketplace::commands::{list_views, source_of, sources_of};
use crate::marketplace::credentials;
use crate::marketplace::manage::{delete, save};
use crate::marketplace::model::MarketplaceInput;
use crate::marketplace::store::MarketplaceRow;
use crate::marketplace::test_support::vault;
use crate::marketplace::{kinds, model::SourceErrorKind};
use crate::passwords::items;
use crate::passwords::model::{ItemHeader, Target, TargetKind};
use crate::passwords::usage::UsageRegistry;

#[path = "credentials_entry_lifecycle_tests.rs"]
mod entry_lifecycle;
#[path = "credentials_form_and_list_tests.rs"]
mod form_and_list;

const TOKEN: &str = "placeholder-token-of-credentials-tests";

fn passwords(db: &VaultDb) -> PasswordsService {
    PasswordsService::new(db.clone())
}

fn typed(username: Option<&str>, secret: &str) -> MarketplaceNewCredentials {
    MarketplaceNewCredentials {
        username: username.map(str::to_owned),
        secret: secret.to_owned().into(),
    }
}

fn input(name: &str, auth: MarketplaceAuthType) -> MarketplaceInput {
    MarketplaceInput {
        id: None,
        name: name.to_owned(),
        base_url: "https://market.example".to_owned(),
        auth_type: auth,
        credentials_item_id: None,
        new_credentials: None,
    }
}

/// A new entry of the user.
async fn user_entry(
    passwords: &PasswordsService,
    title: &str,
    username: Option<&str>,
    password: Option<&str>,
    tags: &[&str],
) -> String {
    passwords
        .create_item(
            &Caller::User,
            &[],
            ItemInput {
                title: Some(title.to_owned()),
                username: username.map(str::to_owned),
                password: password.map(str::to_owned),
                tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
                ..ItemInput::default()
            },
            None,
        )
        .await
        .expect("a user entry")
}

async fn header(db: &VaultDb, id: &str) -> Option<ItemHeader> {
    let id = id.to_owned();
    db.read(move |q| {
        Ok(items::headers_in_scope(q, &Scope::All, &Caller::User)?
            .into_iter()
            .find(|header| header.id == id))
    })
    .await
    .expect("headers")
}

fn row(id: &str, auth: MarketplaceAuthType, item: Option<&str>, url: &str) -> MarketplaceRow {
    MarketplaceRow {
        id: id.to_owned(),
        name: format!("Name {id}"),
        base_url: url.to_owned(),
        enabled: true,
        sort_order: 1,
        auth_type: auth,
        credentials_item_id: item.map(str::to_owned),
    }
}

fn reason(error: HaexError) -> String {
    match error {
        HaexError::Marketplace { reason } => reason,
        other => panic!("not a marketplace error: {other:?}"),
    }
}
