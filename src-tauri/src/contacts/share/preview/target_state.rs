//! What a preview is computed against: the revision of the target and the contacts that could be the same person.

use super::super::envelope::Decoded;
use super::super::model::{ContactShareCandidate, ContactShareReason};
use super::{current_of, digits};
use crate::contacts::card::received;
use crate::contacts::kinds;
use crate::contacts::model::Contact;
use crate::contacts::store;
use crate::error::Result;
use crate::storage::query::Query;
use crate::sync::keys;
use sha2::{Digest, Sha256};

/// A snapshot of what the preview was computed against: the target's fields, values and the cards
/// stored on it. Opaque to the window; accepting must give it back unchanged (FR-024d).
pub(super) fn revision_of(q: &mut impl Query, contact: &Contact) -> Result<String> {
    let mut hasher = Sha256::new();
    let mut put = |text: &str| {
        hasher.update(text.len().to_le_bytes());
        hasher.update(text.as_bytes());
    };
    put(&contact.id);
    put(&contact.updated_at);
    for column in [
        "display_name",
        "given_name",
        "family_name",
        "middle_name",
        "name_prefix",
        "name_suffix",
        "nickname",
        "organization",
        "job_title",
        "note",
    ] {
        put(current_of(&contact.head, column).as_deref().unwrap_or(""));
    }
    for value in &contact.values {
        put(&value.id);
        put(&value.kind);
        put(&value.label);
        put(&value.value);
    }
    for hash in received::hashes_of_contact(q, &contact.id)? {
        put(&hash);
    }
    Ok(keys::hex(&hasher.finalize()))
}

/// Contacts that share a phone number or an e-mail address with the share, as hints (FR-024).
pub(super) fn hints(q: &mut impl Query, decoded: &Decoded) -> Result<Vec<ContactShareCandidate>> {
    let phones: Vec<String> = decoded
        .envelope
        .values
        .iter()
        .filter(|value| value.kind == kinds::PHONE)
        .map(|value| digits(&value.value))
        .filter(|number| !number.is_empty())
        .collect();
    let emails: Vec<String> = decoded
        .envelope
        .values
        .iter()
        .filter(|value| value.kind == kinds::EMAIL)
        .map(|value| value.value.trim().to_lowercase())
        .collect();
    if phones.is_empty() && emails.is_empty() {
        return Ok(Vec::new());
    }
    Ok(store::headers(q)?
        .into_iter()
        .filter(|header| !header.is_self && !header.blocked)
        .filter(|header| {
            header
                .phones
                .iter()
                .any(|phone| phones.contains(&digits(phone)))
                || header
                    .emails
                    .iter()
                    .any(|email| emails.contains(&email.trim().to_lowercase()))
        })
        .map(|header| ContactShareCandidate {
            id: header.id,
            name: header.name,
            reason: ContactShareReason::Hint,
        })
        .collect())
}
