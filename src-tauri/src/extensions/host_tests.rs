//! The context haex-vault's window reports for the frames (spec 108): scheme, language and the
//! colour token map, stored whole and bounded.

use std::collections::BTreeMap;

use super::host::ExtensionHost;

fn map(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn the_map_is_stored_and_a_context_without_one_has_none() {
    let host = ExtensionHost::default();
    assert!(host.context().tokens.is_empty());

    let tokens = map(&[
        ("--primary", "oklch(0.628 0.137 237)"),
        ("--hover", "oklch(0.97 0.006 240)"),
    ]);
    assert!(host.set_context("dark", "en", &tokens));
    assert_eq!(host.context().tokens, tokens);
}

#[test]
fn an_unchanged_context_reports_unchanged_and_each_part_counts() {
    let host = ExtensionHost::default();
    let tokens = map(&[("--primary", "red")]);
    assert!(host.set_context("light", "de", &tokens));
    assert!(!host.set_context("light", "de", &tokens));

    // the map alone
    assert!(host.set_context("light", "de", &map(&[("--primary", "blue")])));
    // the scheme alone, with the same map
    assert!(host.set_context("dark", "de", &map(&[("--primary", "blue")])));
    // the language alone
    assert!(host.set_context("dark", "en", &map(&[("--primary", "blue")])));
}

#[test]
fn an_empty_map_is_valid_and_replaces_a_stored_one() {
    let host = ExtensionHost::default();
    host.set_context("light", "de", &map(&[("--primary", "red")]));
    assert!(host.set_context("light", "de", &BTreeMap::new()));
    assert!(host.context().tokens.is_empty());
}

#[test]
fn entries_that_break_the_shape_are_dropped_and_the_rest_stays() {
    let host = ExtensionHost::default();
    let long_value = "a".repeat(121);
    let long_name = format!("--{}", "a".repeat(49));
    let tokens = map(&[
        ("--primary", "oklch(0.628 0.137 237)"),
        ("--hover", "#c026d3"),
        ("--Primary", "red"),            // upper case in the name
        ("--", "red"),                   // no name
        ("primary", "red"),              // no `--`
        ("--has space", "red"),          // a space in the name
        (long_name.as_str(), "red"),     // name too long
        ("--empty", ""),                 // empty value
        ("--long", long_value.as_str()), // value too long
        ("--semicolon", "red; background: url(x)"),
        ("--brace", "red}"),
        ("--quote", "\"red\""),
        ("--newline", "red\nblue"),
    ]);
    host.set_context("light", "de", &tokens);
    assert_eq!(
        host.context().tokens,
        map(&[
            ("--primary", "oklch(0.628 0.137 237)"),
            ("--hover", "#c026d3")
        ]),
    );
}

#[test]
fn more_than_sixty_four_valid_entries_keep_the_first_sixty_four_by_name() {
    let host = ExtensionHost::default();
    let tokens: BTreeMap<String, String> = (0..80)
        .map(|n| (format!("--t{n:02}"), "red".to_owned()))
        .collect();
    host.set_context("light", "de", &tokens);

    let stored = host.context().tokens;
    assert_eq!(stored.len(), 64);
    assert_eq!(stored.keys().next().map(String::as_str), Some("--t00"));
    assert_eq!(stored.keys().last().map(String::as_str), Some("--t63"));
}

#[test]
fn a_theme_outside_the_sdk_names_counts_as_system() {
    let host = ExtensionHost::default();
    host.set_context("sepia", "de", &BTreeMap::new());
    assert_eq!(host.context().theme, "system");
}

#[test]
fn a_fresh_host_has_no_backend_runtime_and_the_first_use_creates_exactly_one() {
    let host = ExtensionHost::default();
    assert!(
        !host.backends_started(),
        "no engine and no ticker before the first backend call"
    );

    let first = host.backends() as *const _;
    assert!(host.backends_started());
    assert_eq!(
        first,
        host.backends() as *const _,
        "the same runtime every time"
    );
}
