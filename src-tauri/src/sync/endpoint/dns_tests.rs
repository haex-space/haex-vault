use super::*;

/// An empty list would bring back iroh's own fallback servers, Google's among them.
#[test]
fn the_fallback_is_quad9_and_not_the_list_of_iroh() {
    let shown = format!("{:?}", builder());
    assert!(shown.contains("9.9.9.9:53"), "{shown}");
    assert!(shown.contains("9.9.9.9:853"), "{shown}");
    assert!(!shown.contains("8.8.8.8"), "{shown}");
}
