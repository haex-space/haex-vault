use super::*;

#[test]
fn every_shipped_suggestion_can_be_permitted() {
    let topics = suggestions();

    assert!(!topics.is_empty());
    for source in topics.iter().flat_map(|topic| &topic.sources) {
        assert_eq!(refusal(&source.address), None, "{}", source.address);
    }
}

#[test]
fn a_wildcard_over_sites_of_different_owners_is_refused() {
    assert_eq!(
        refusal("https://*.co.uk/*"),
        Some(SourceRefusal::PublicSuffix)
    );
    assert_eq!(
        refusal("https://wiki*.org/*"),
        Some(SourceRefusal::MisplacedWildcard)
    );
}
