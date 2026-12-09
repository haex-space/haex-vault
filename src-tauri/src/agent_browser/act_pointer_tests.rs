use super::*;
use crate::agent_browser::submit::Facts;

fn submit_button(url: &str, value: &str) -> Located {
    Located {
        n: Some(3),
        target: Target {
            kind: "button".to_owned(),
            name: "Send".to_owned(),
            url: url.to_owned(),
            facts: Facts {
                tag: "button".to_owned(),
                kind: "submit".to_owned(),
                form: true,
            },
            fields: vec![(
                "email".to_owned(),
                value.to_owned(),
                false,
                "email".to_owned(),
            )],
            ..Target::default()
        },
    }
}

fn plain(url: &str) -> Located {
    Located {
        n: Some(1),
        target: Target {
            kind: "div".to_owned(),
            name: "Zone".to_owned(),
            url: url.to_owned(),
            ..Target::default()
        },
    }
}

#[test]
fn a_changed_value_or_site_is_not_the_element_that_was_asked_about() {
    let asked = submit_button("https://a.example/", "a@example.org");
    assert!(asked.same(&submit_button("https://a.example/", "a@example.org")));
    assert!(!asked.same(&submit_button("https://a.example/", "b@example.org")));
    assert!(!asked.same(&submit_button("https://b.example/", "a@example.org")));
}

#[test]
fn a_drag_asks_about_the_site_of_the_end_that_submits() {
    let (effect, fields, site) = drag_question(
        &plain("https://a.example/"),
        &submit_button("https://b.example/", "x"),
    );
    assert_eq!(effect, Effect::Submit);
    assert_eq!(fields.len(), 1);
    assert_eq!(site, "https://b.example/");
    let (_, _, site) = drag_question(&plain("https://a.example/"), &plain("https://b.example/"));
    assert_eq!(site, "https://a.example/");
}
