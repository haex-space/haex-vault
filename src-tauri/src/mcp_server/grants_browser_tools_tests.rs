//! Browser tools and the website rules of a grant.

use super::*;

#[test]
fn the_browser_tools_need_the_group_switched_on() {
    let catalog = vec![
        action("browser.page.read", "browser", "read", true),
        action("settings.get", "settings.read", "read", true),
    ];
    let off = default_rights();
    assert!(
        !names(offers(&off, &Reach::default(), &catalog)).contains(&"browser.page.read".to_owned())
    );
    assert!(check(&off, &Reach::default(), &catalog, "browser_page_read").is_none());

    let on = Rights {
        browser: Some(BrowserRights::default()),
        ..default_rights()
    };
    assert!(
        names(offers(&on, &Reach::default(), &catalog)).contains(&"browser.page.read".to_owned())
    );
    assert!(check(&on, &Reach::default(), &catalog, "browser_page_read").is_some());
}

#[test]
fn a_plain_http_website_can_only_be_read() {
    let reading = Rights {
        browser: Some(browser(&[("http://intranet.example", SiteLevel::Read)])),
        ..default_rights()
    };
    assert_eq!(validate(&reading), Ok(()));
    let operating = Rights {
        browser: Some(browser(&[("http://intranet.example", SiteLevel::Operate)])),
        ..default_rights()
    };
    assert_eq!(
        validate(&operating),
        Err(InvalidRights::PlainSite(
            "http://intranet.example".to_owned()
        ))
    );
}

/// FR-047: a listed website can be blocked, "all other websites" cannot.
#[test]
fn only_a_listed_website_can_be_blocked() {
    let blocking = Rights {
        browser: Some(BrowserRights {
            all: Some(SiteLevel::Operate),
            ..browser(&[
                ("https://bank.example", SiteLevel::Blocked),
                ("http://intranet.example", SiteLevel::Blocked),
            ])
        }),
        ..default_rights()
    };
    assert_eq!(validate(&blocking), Ok(()));
    let all_blocked = Rights {
        browser: Some(BrowserRights {
            all: Some(SiteLevel::Blocked),
            ..BrowserRights::default()
        }),
        ..default_rights()
    };
    assert_eq!(validate(&all_blocked), Err(InvalidRights::BlockedAll));
}

#[test]
fn the_window_cannot_send_a_website_that_is_none() {
    for bad in ["file:///etc", "javascript:x", "https://u:p@example.com"] {
        let sent = json!({ "operate": {}, "browser": { "sites": { bad: { "level": "read" } } } });
        assert!(
            serde_json::from_value::<Rights>(sent).is_err(),
            "{bad} must not reach the rights"
        );
    }
    let sent = json!({ "operate": {}, "browser": { "sites": { "https://EXAMPLE.com/x": { "level": "operate" } } } });
    let rights: Rights = serde_json::from_value(sent).expect("rights");
    let sites = rights.browser.expect("on").sites;
    assert!(sites.contains_key(&Site::parse("https://example.com").expect("site")));
}
