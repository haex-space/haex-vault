//! The fields a contact has once, as a share names them and as the target holds them now.

use super::super::envelope::Decoded;
use super::super::model::ContactShareItemKind;
use crate::contacts::model::Head;

pub(super) fn filled(text: &Option<String>) -> Option<String> {
    text.as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// A phone number as its digits, so `0170 123-45 67` and `01701234567` are the same.
pub(super) fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// The fields a contact has once, as the share names them: the item, the column, the text of the
/// share and what the target says now.
pub(super) fn head_fields(
    decoded: &Decoded,
    target: Option<&Head>,
) -> Vec<(ContactShareItemKind, &'static str, String, Option<String>)> {
    let parts = &decoded.envelope.name_parts;
    let head = &decoded.envelope.head;
    let part = |field: &str| ContactShareItemKind::NamePart {
        field: field.to_owned(),
    };
    let rows = [
        (part("prefix"), "name_prefix", &parts.prefix),
        (part("given"), "given_name", &parts.given),
        (part("middle"), "middle_name", &parts.middle),
        (part("family"), "family_name", &parts.family),
        (part("suffix"), "name_suffix", &parts.suffix),
        (
            ContactShareItemKind::DisplayName,
            "display_name",
            &head.display_name,
        ),
        (ContactShareItemKind::Nickname, "nickname", &head.nickname),
        (
            ContactShareItemKind::Organization,
            "organization",
            &head.organization,
        ),
        (ContactShareItemKind::JobTitle, "job_title", &head.job_title),
        (ContactShareItemKind::Note, "note", &head.note),
    ];
    rows.into_iter()
        .filter_map(|(kind, column, incoming)| {
            let text = filled(incoming)?;
            let current = target.and_then(|head| current_of(head, column));
            Some((kind, column, text, current))
        })
        .collect()
}

pub(super) fn current_of(head: &Head, column: &str) -> Option<String> {
    let field = match column {
        "display_name" => &head.display_name,
        "given_name" => &head.given_name,
        "family_name" => &head.family_name,
        "middle_name" => &head.middle_name,
        "name_prefix" => &head.name_prefix,
        "name_suffix" => &head.name_suffix,
        "nickname" => &head.nickname,
        "organization" => &head.organization,
        "job_title" => &head.job_title,
        "note" => &head.note,
        _ => return None,
    };
    filled(field)
}

pub(super) fn head_fields_have_parts(decoded: &Decoded) -> bool {
    let parts = &decoded.envelope.name_parts;
    [
        &parts.prefix,
        &parts.given,
        &parts.middle,
        &parts.family,
        &parts.suffix,
    ]
    .into_iter()
    .any(|part| filled(part).is_some())
}
