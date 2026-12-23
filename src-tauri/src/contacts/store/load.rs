//! Contact reads, with a separate path for stored fields used by merge writes.

use super::*;

/// One contact with its values and groups, including projected generated name parts.
pub fn load(q: &mut impl Query, contact_id: &str) -> Result<Contact> {
    let mut contact = load_stored(q, contact_id)?;
    contact.head = crate::contacts::names::with_generated_vault_name(q, contact_id, contact.head)?;
    let texts = |kind: &str| -> Vec<String> {
        contact
            .values
            .iter()
            .filter(|value| value.kind == kind)
            .map(|value| value.value.clone())
            .collect()
    };
    contact.name = derived_name(&contact.head, &texts(PHONE), &texts(EMAIL));
    Ok(contact)
}

/// A contact with its persisted fields, without projected generated names.
///
/// Write flows that compare or merge stored fields must not treat a generated projection as user
/// data.
pub(crate) fn load_stored(q: &mut impl Query, contact_id: &str) -> Result<Contact> {
    let row = q
        .query_row(
            &format!("{SELECT_CONTACT} WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM haex_contacts_values v WHERE v.contact_id = haex_contacts.id AND v.kind = ?2)"),
            params![contact_id, MERGED_INTO_KIND],
            contact_row,
        )?
        .ok_or(HaexError::ContactsNotFound)?;
    let values = values_of(q, contact_id)?;
    let texts = |kind: &str| -> Vec<String> {
        values
            .iter()
            .filter(|value| value.kind == kind)
            .map(|value| value.value.clone())
            .collect()
    };
    let name = derived_name(&row.head, &texts(PHONE), &texts(EMAIL));
    Ok(Contact {
        id: row.id,
        name,
        head: row.head,
        photo: row.photo,
        origin: row.origin,
        groups: groups_of(q, contact_id)?,
        targets: targets::of(q, contact_id)?,
        issues: targets::issues_of(q, contact_id)?,
        card: super::super::card::received::of(q, contact_id)?,
        is_self: ids::is_self(contact_id),
        values,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}
