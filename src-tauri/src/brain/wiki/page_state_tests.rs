//! Adding and renaming a page and the trash against a real vault (spec 133), below the Tauri
//! wrapper.

use serde_json::{json, Value};

use super::super::tests::{id_of, mass, open, pendulum, statement, titles, written};
use super::super::{contents, graph, propose, save};
use super::*;
use crate::brain::tools::test_world::World;

#[test]
fn a_title_the_wiki_has_is_refused_and_another_wiki_may_use_it() {
    let world = World::new();
    let taken = add_page(&world.db, " Physik ", " Pendel ").expect("an answer");
    assert_eq!(taken, json!({ "refused": { "kind": "title_taken" } }));
    let other = add_page(&world.db, "Uhren", "Pendel").expect("an answer");
    assert_eq!(other["page"]["title"], "Pendel");
}

#[test]
fn a_page_without_a_title_or_a_wiki_is_refused() {
    let world = World::new();
    for (wiki, title) in [("Physik", " "), (" ", "Feder")] {
        let answer = add_page(&world.db, wiki, title).expect("an answer");
        assert_eq!(answer, json!({ "refused": { "kind": "name_missing" } }));
    }
    let wikis = contents(&world.db).expect("contents");
    assert_eq!(wikis.as_array().expect("wikis").len(), 1);
}

#[test]
fn a_title_no_link_could_name_is_refused() {
    let world = World::new();
    for title in ["C#", "a|b", "[x", "x]"] {
        let answer = add_page(&world.db, "Physik", title).expect("an answer");
        assert_eq!(
            answer,
            json!({ "refused": { "kind": "title_not_linkable" } }),
            "{title}"
        );
    }
}

fn rename(world: &World, page: PageId, title: &str) -> Value {
    super::rename(&world.db, &world.env(), page, title).expect("an answer")
}

fn move_page(world: &World, page: PageId, trashed: bool) -> Value {
    set_trashed(&world.db, &world.env(), page, trashed).expect("the page")
}

/// The titles of the pages the sidebar lists.
fn listed(world: &World) -> Vec<String> {
    let wikis = contents(&world.db).expect("contents");
    let pages = wikis[0]["pages"].as_array().expect("pages");
    pages
        .iter()
        .map(|page| page["title"].as_str().expect("a title").to_owned())
        .collect()
}

#[test]
fn a_renamed_page_is_still_opened_by_links_with_its_earlier_title() {
    let world = World::new();
    let page = pendulum(&world);
    let linking = written(&world, "Uhr", "Darin schwingt ein [[Pendel]].");

    let renamed = rename(&world, page, " Schwerependel ");
    assert_eq!(renamed["page"]["title"], "Schwerependel");
    assert_eq!(listed(&world), ["Schwerependel", "Uhr"]);
    let shown = open(&world, linking);
    let head = &shown["heads"][0];
    assert_eq!(head["own_text"], "Darin schwingt ein [[Pendel]].");
    assert_eq!(head["links"][0]["target"], "Pendel");
    assert_eq!(head["links"][0]["page"]["title"], "Schwerependel");
    // Back to the title it had.
    assert_eq!(rename(&world, page, "Pendel")["page"]["title"], "Pendel");
}

#[test]
fn a_title_that_is_not_free_is_refused_with_the_reason() {
    let world = World::new();
    let page = pendulum(&world);
    let spring = written(&world, "Feder", "Aus Stahl.");
    rename(&world, page, "Schwerependel");

    let refusals = [
        ("Schwerependel", json!({ "kind": "title_taken" })),
        (
            "Pendel",
            json!({ "kind": "title_earlier", "title": "Schwerependel" }),
        ),
        ("C#", json!({ "kind": "title_not_linkable" })),
        (" ", json!({ "kind": "name_missing" })),
    ];
    for (title, refusal) in refusals {
        assert_eq!(rename(&world, spring, title)["refused"], refusal, "{title}");
        let added = add_page(&world.db, "Physik", title).expect("an answer");
        assert_eq!(added["refused"], refusal, "{title}");
    }
    move_page(&world, page, true);
    for title in ["Schwerependel", "Pendel"] {
        let refusal = json!({ "kind": "title_in_trash" });
        assert_eq!(rename(&world, spring, title)["refused"], refusal, "{title}");
    }
}

#[test]
fn a_page_in_the_trash_rests_with_its_claims_until_it_is_restored() {
    let world = World::new();
    mass(&world);
    let page = pendulum(&world);
    let linking = written(&world, "Uhr", "Darin schwingt ein [[Pendel]].");
    let wiki = id_of(&contents(&world.db).expect("contents")[0]);
    let found = || titles(&world, json!({ "terms": "Pendel" }));
    let edges = || {
        graph(&world.db, wiki)
            .expect("a graph")
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!((found().1, edges()), (1, 1));

    assert_eq!(move_page(&world, page, true)["trashed"], true);
    assert_eq!(listed(&world), ["Uhr"]);
    assert_eq!(found(), (vec!["Uhr".to_owned()], 0));
    assert_eq!(edges(), 0);
    let shown = open(&world, page);
    assert_eq!(shown["page"]["trashed"], true);
    assert_eq!(shown["claims"][0]["resting"], true);
    let link = &open(&world, linking)["heads"][0]["links"][0];
    assert_eq!(link["page"]["trashed"], true);
    let trashed = trash(&world.db).expect("the trash");
    assert_eq!(trashed[0]["page"]["title"], "Pendel");
    assert_eq!(trashed[0]["wiki"], "Physik");
    assert!(trashed[0]["at"].as_str().expect("a time").ends_with('Z'));

    assert_eq!(move_page(&world, page, false)["trashed"], false);
    assert_eq!(listed(&world), ["Pendel", "Uhr"]);
    assert_eq!((found().1, edges()), (1, 1));
    assert_eq!(trash(&world.db).expect("the trash"), json!([]));
}

#[test]
fn a_page_in_the_trash_is_not_changed_by_a_window_that_still_shows_it() {
    let world = World::new();
    let page = pendulum(&world);
    let quote = "Das Pendel ist schwer.";
    let statement = statement(&world, quote, quote);
    move_page(&world, page, true);
    let (db, env) = (&world.db, &world.env());
    for answer in [
        super::rename(db, env, page, "Schwerependel"),
        save(db, env, page, "Neuer Text.", "", None),
        propose(db, env, statement),
    ] {
        let answer = answer.expect("an answer");
        assert_eq!(answer["refused"]["kind"], "page_in_trash", "{answer}");
    }
    let shown = open(&world, page);
    assert_eq!(
        (&shown["heads"], &shown["claims"]),
        (&json!([]), &json!([]))
    );
}
