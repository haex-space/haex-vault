//! The title of an imported pass is built from a bounded part of the file.

use std::cell::Cell;

use serde_json::{json, Value};

use super::title_of;

#[test]
fn the_title_translates_only_the_primary_fields_it_uses() {
    let fields: Vec<Value> = (0..100).map(|_| json!({ "value": "a" })).collect();
    let style = json!({ "primaryFields": fields });
    let calls = Cell::new(0);
    let title = title_of(
        "boardingPass",
        style.as_object().expect("style"),
        &|text| {
            calls.set(calls.get() + 1);
            text.to_owned()
        },
        None,
        None,
        None,
        None,
        "en",
    );
    assert!(title.contains("a → a"), "{title}");
    assert_eq!(calls.get(), 2);
}
