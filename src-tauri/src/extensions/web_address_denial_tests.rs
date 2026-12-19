//! A denial is no permission to look a name up (spec 123 FR-013): the lookup of an
//! extension-chosen name is a channel to the name's owner, so a refused extension must not have
//! it either.

use super::{asked, denied, get, vet, Table};

#[tokio::test]
async fn a_denied_row_does_not_let_the_name_reach_the_resolver() {
    let table = Table::with("secret.example.org", &[&["203.0.113.9"]]);
    let refused = vet(
        &table,
        &[denied("*", "*")],
        &get(),
        "https://secret.example.org/",
    )
    .await;
    assert_eq!(refused.expect_err("denied").code.as_u16(), 1002);
    assert_eq!(table.lookups(), 0, "no lookup under a denial of everything");
}

#[tokio::test]
async fn a_denied_loopback_class_alone_leaves_the_public_question_and_no_lookup() {
    // Answering that question with a grant leads to the denial on the next call, once the name
    // may be resolved and turns out to be loopback (`a_denied_class_is_refused_not_asked`).
    let table = Table::with("secret.example.org", &[&["203.0.113.9"]]);
    let only_loopback = [denied("*", "loopback+https://secret.example.org/*")];
    let (_, class) = asked(
        vet(
            &table,
            &only_loopback,
            &get(),
            "https://secret.example.org/",
        )
        .await,
        "only a denied loopback class",
    );
    assert_eq!((class, table.lookups()), (None, 0));
}
