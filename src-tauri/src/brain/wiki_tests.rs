//! The wiki app's commands against a real vault (spec 133), below the Tauri wrapper.

use brain_core::ids::{PageId, PageVersionId};
use serde_json::{json, Value};

use super::*;
use crate::brain::tools::test_world::{assistant, World, MASS};
use crate::brain::tools::PROPOSE;

fn id_of(value: &Value) -> Uuid {
    value["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

/// The page "Pendel" that every world has.
fn pendulum(world: &World) -> PageId {
    let wikis = contents(&world.db).expect("contents");
    PageId::from_uuid(id_of(&wikis[0]["pages"][0]))
}

fn save(world: &World, page: PageId, text: &str, parent: Option<PageVersionId>) -> Value {
    save_noted(world, page, text, "edited", parent)
}

fn save_noted(
    world: &World,
    page: PageId,
    text: &str,
    note: &str,
    parent: Option<PageVersionId>,
) -> Value {
    super::save(&world.db, &world.env(), page, text, note, parent).expect("an answer")
}

fn version_of(saved: &Value) -> PageVersionId {
    PageVersionId::from_uuid(id_of(&saved["version"]))
}

fn open(world: &World, id: PageId) -> Value {
    page(&world.db, &world.env(), id, "de")
        .expect("read")
        .expect("the page")
}

/// A measured mass of the pendulum, integrated; its claim id.
fn mass(world: &World) -> String {
    let value: Value = serde_json::from_str(MASS).expect("json");
    let text = "Das Pendel hat die Masse m = 0,50 kg.";
    let input = world.quoted("a.txt", text, json!({ "structured": value }));
    let result = world.run(&assistant(), PROPOSE, input).expect("a proposal");
    assert_eq!(result["stage"], "integrated", "{result}");
    let opened = open(world, pendulum(world));
    opened["claims"][0]["id"]
        .as_str()
        .expect("an id")
        .to_owned()
}

#[test]
fn the_contents_list_every_wiki_with_its_pages() {
    let world = World::new();
    add_page(&world.db, "Biologie", "Zelle").expect("a page");
    add_page(&world.db, "Physik", "Feder").expect("a page");
    let wikis = contents(&world.db).expect("contents");
    let titles = |wiki: &Value| -> Vec<String> {
        wiki["pages"]
            .as_array()
            .expect("pages")
            .iter()
            .map(|page| page["title"].as_str().expect("a title").to_owned())
            .collect()
    };
    assert_eq!(wikis[0]["name"], "Biologie");
    assert_eq!(titles(&wikis[0]), ["Zelle"]);
    assert_eq!(wikis[1]["name"], "Physik");
    assert_eq!(titles(&wikis[1]), ["Feder", "Pendel"]);
}

#[test]
fn a_page_shows_its_text_its_claims_and_who_links_to_it() {
    let world = World::new();
    let page = pendulum(&world);
    let claim = mass(&world);
    let text = format!("Es wiegt wenig {{{{claim:{claim}}}}}. Siehe [[Feder]].");
    save(&world, page, &text, None);
    let spring = add_page(&world.db, "Physik", "Feder").expect("a page");
    let spring = PageId::from_uuid(id_of(&spring["page"]));

    let shown = open(&world, page);
    assert_eq!(shown["wiki"], "Physik");
    assert_eq!(shown["conflict"], false);
    let head = &shown["heads"][0];
    assert_eq!(head["statements"][0]["mark"], "verified", "{head}");
    assert_eq!(head["statements"][1]["mark"], "own_note", "{head}");
    assert_eq!(head["links"][0]["page"]["title"], "Feder");
    // Controlled terms are said in the window's language, in the claims and in the references.
    for claim in [&shown["claims"][0], &head["references"][0]["claim"]] {
        let content = &claim["content"]["structured"];
        assert_eq!(content["property"]["value"], "Masse", "{claim}");
        assert_eq!(claim["quotes"][0]["source"]["locator"], "a.txt");
    }

    let target = open(&world, spring);
    assert_eq!(target["backlinks"][0]["page"]["title"], "Pendel");
    assert_eq!(target["heads"], json!([]), "a page may have no text yet");
}

#[test]
fn a_page_that_does_not_exist_is_no_error() {
    let world = World::new();
    let missing = page(
        &world.db,
        &world.env(),
        PageId::from_uuid(Uuid::nil()),
        "de",
    );
    assert_eq!(missing.expect("read"), None);
}

fn words(terms: &str) -> Wanted {
    Wanted {
        terms: terms.to_owned(),
        ..Wanted::default()
    }
}

/// `wanted` as the window sends it.
fn titles(world: &World, wanted: Value) -> (Vec<String>, usize) {
    let wanted: Wanted = serde_json::from_value(wanted).expect("what is wanted");
    let found = search(&world.db, &world.env(), &wanted, "de").expect("a search");
    let titles = found["pages"]
        .as_array()
        .expect("pages")
        .iter()
        .map(|hit| hit["page"]["title"].as_str().expect("a title").to_owned())
        .collect();
    (titles, found["claims"].as_array().expect("claims").len())
}

/// The page `title` of the wiki "Physik" with `text`.
fn written(world: &World, title: &str, text: &str) -> PageId {
    let added = add_page(&world.db, "Physik", title).expect("a page");
    let page = PageId::from_uuid(id_of(&added["page"]));
    save(world, page, text, None);
    page
}

#[test]
fn a_tag_or_a_property_lists_exactly_the_pages_that_carry_it() {
    let world = World::new();
    mass(&world);
    let page = pendulum(&world);
    written(
        &world,
        "Feder",
        "---\nstatus: fertig\n---\nAus Stahl #mechanik.",
    );
    written(
        &world,
        "Uhr",
        "---\nstatus: offen\n---\nAus Messing #Mechanik.",
    );
    let own = |wanted| titles(&world, wanted).0;

    assert_eq!(own(json!({ "tag": "mechanik" })), ["Feder", "Uhr"]);
    assert_eq!(own(json!({ "property": ["status", "offen"] })), ["Uhr"]);
    assert_eq!(
        own(json!({ "tag": "mechanik", "terms": "Stahl" })),
        ["Feder"]
    );
    assert_eq!(
        titles(&world, json!({ "tag": "mechanik", "terms": "Pendel" })),
        (vec![], 0),
        "neither the page nor the claim of a page without the tag"
    );

    save(&world, page, "Es schwingt #mechanik.", None);
    assert_eq!(
        titles(&world, json!({ "tag": "mechanik", "terms": "Pendel" })),
        (vec!["Pendel".to_owned()], 1)
    );
}

#[test]
fn the_labels_are_the_tags_and_properties_of_the_current_texts_with_their_pages() {
    let world = World::new();
    assert_eq!(
        labels(&world.db).expect("labels"),
        json!({ "tags": [], "properties": [] })
    );
    written(&world, "Feder", "---\nstatus: offen\n---\n#stahl #mechanik");
    let clock = written(&world, "Uhr", "---\nstatus: offen\n---\n#mechanik #alt");
    let head = open(&world, clock)["heads"][0].clone();
    let parent = Some(PageVersionId::from_uuid(id_of(&head)));
    save(&world, clock, "---\nstatus: offen\n---\n#mechanik", parent);

    assert_eq!(
        labels(&world.db).expect("labels"),
        json!({
            "tags": [{ "tag": "mechanik", "pages": 2 }, { "tag": "stahl", "pages": 1 }],
            "properties": [{ "key": "status", "value": "offen", "pages": 2 }],
        })
    );
}

#[test]
fn the_graph_holds_the_links_between_the_pages_of_one_wiki() {
    let world = World::new();
    let pendulum = pendulum(&world);
    let spring = written(&world, "Feder", "Siehe [[Pendel]] und [[Fehlt]].");
    let cell = add_page(&world.db, "Biologie", "Zelle").expect("a page");
    save(
        &world,
        PageId::from_uuid(id_of(&cell["page"])),
        "Nur [[Zelle]].",
        None,
    );
    let wikis = contents(&world.db).expect("contents");
    let of = |index: usize| graph(&world.db, id_of(&wikis[index])).expect("a graph");

    assert_eq!(wikis[1]["name"], "Physik");
    assert_eq!(
        of(1),
        json!([{ "from": spring.to_string(), "to": pendulum.to_string() }])
    );
    assert_eq!(of(0), json!([]), "a page has no line to itself");
}

#[test]
fn the_search_lists_pages_and_claims_apart() {
    let world = World::new();
    mass(&world);
    let page = pendulum(&world);
    save(&world, page, "Eine Uhr aus Messing.", None);

    let by_text = search(&world.db, &world.env(), &words("Messing"), "de").expect("a search");
    assert_eq!(by_text["pages"][0]["kind"], "own_text", "{by_text}");
    assert_eq!(by_text["claims"], json!([]));

    let both = search(&world.db, &world.env(), &words("Pendel"), "de").expect("a search");
    assert_eq!(both["pages"][0]["kind"], "title", "{both}");
    assert_eq!(both["claims"].as_array().expect("claims").len(), 1);
}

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
fn a_refused_text_is_an_answer_and_stores_nothing() {
    let world = World::new();
    let page = pendulum(&world);
    let first = version_of(&save(&world, page, "Erster Stand.", None));
    for (text, refusal) in [
        (
            "Gut.\n\n<b>fett</b>",
            json!({ "kind": "raw_html", "line": 3 }),
        ),
        (
            "---\na: {b: c}\n---\n",
            json!({ "kind": "nested_property", "key": "a" }),
        ),
        (
            "---\na: 1\na: 2\n---\n",
            json!({ "kind": "duplicate_property", "key": "a" }),
        ),
        (
            "---\na: 1\nbroken\n---\n",
            json!({ "kind": "not_a_property", "line": 3 }),
        ),
        (
            "---\na: [b\n---\n",
            json!({ "kind": "malformed_list", "key": "a" }),
        ),
        ("---\na: 1\n", json!({ "kind": "malformed_properties" })),
        (&"a".repeat(256 * 1024 + 1), json!({ "kind": "too_long" })),
    ] {
        let answer = save(&world, page, text, Some(first));
        assert_eq!(answer, json!({ "refused": refusal }));
    }
    assert_eq!(open(&world, page)["heads"][0]["own_text"], "Erster Stand.");
}

#[test]
fn a_text_is_saved_without_a_note_too() {
    let world = World::new();
    let page = pendulum(&world);
    let first = save_noted(&world, page, "Eins.", "  ", None);
    assert_eq!(first["version"]["reason"], NO_NOTE);
    let parent = Some(version_of(&first));
    let second = save_noted(&world, page, "Zwei.", " Tippfehler ", parent);
    assert_eq!(second["version"]["reason"], "Tippfehler");
}

#[test]
fn two_edits_of_one_version_are_a_conflict_until_they_are_merged() {
    let world = World::new();
    let page = pendulum(&world);
    let first = version_of(&save(&world, page, "Eins.", None));
    let left = version_of(&save(&world, page, "Zwei.", Some(first)));
    let right = version_of(&save(&world, page, "Drei.", Some(first)));
    let shown = open(&world, page);
    assert_eq!(shown["conflict"], true);
    assert_eq!(shown["heads"].as_array().expect("heads").len(), 2);

    let merged = stored(page_text::merge_page_text(
        &world.db,
        &world.env(),
        &Actor::User,
        page,
        "Zwei und drei.",
        &[left, right],
    ))
    .expect("a merge");
    assert_eq!(merged["version"]["own_text"], "Zwei und drei.");
    assert_eq!(open(&world, page)["conflict"], false);
}

/// The user's statement about the pendulum, resting on `quote` from a source that says `served`.
fn statement(world: &World, served: &str, quote: &str) -> Value {
    world.quoted("a.txt", served, json!({}));
    proposal(&Statement {
        wiki: "Physik".into(),
        page: "Pendel".into(),
        ty: "assessment".into(),
        text: "Das Pendel wiegt ein halbes Kilo.".into(),
        source: "a.txt".into(),
        quote: quote.into(),
        language: "de".into(),
        holder: "Das Labor".into(),
        given_on: Some(PartialDate {
            year: 2026,
            month: Some(12),
            day: None,
        }),
    })
}

const WRITTEN: &str = "Das Pendel hat die Masse m = 0,50 kg.";

#[test]
fn a_statement_with_a_quote_from_its_source_becomes_a_claim_of_the_page() {
    let world = World::new();
    let input = statement(&world, WRITTEN, WRITTEN);
    let answer = propose(&world.db, &world.env(), input).expect("an answer");
    let claim = answer["claim"]
        .as_str()
        .unwrap_or_else(|| panic!("{answer}"));
    let shown = open(&world, pendulum(&world));
    assert_eq!(shown["claims"].as_array().expect("claims").len(), 1);
    assert_eq!(shown["claims"][0]["id"], claim);
    assert_eq!(answer["disagreements"], 0);
}

#[test]
fn a_statement_that_stands_on_another_page_is_answered_with_that_page() {
    let world = World::new();
    let input = statement(&world, WRITTEN, WRITTEN);
    let first = propose(&world.db, &world.env(), input.clone()).expect("an answer");
    assert_eq!(first["page"]["title"], "Pendel");
    add_page(&world.db, "Physik", "Messreihe").expect("a page");
    world.quoted("b.txt", WRITTEN, json!({}));
    let mut again = input;
    again["page"] = json!("Messreihe");
    again["quotes"][0]["source"] = json!("b.txt");
    let answer = propose(&world.db, &world.env(), again).expect("an answer");
    assert_eq!(answer["claim"], first["claim"], "{answer}");
    assert_eq!(answer["page"], first["page"]);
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

#[test]
fn a_statement_that_becomes_no_claim_is_no_success() {
    let world = World::new();
    let mut input = statement(&world, WRITTEN, WRITTEN);
    input["position"] = json!({ "holder": "Das Labor" });
    let answer = propose(&world.db, &world.env(), input).expect("an answer");
    assert_eq!(answer, json!({ "refused": { "kind": "not_integrated" } }));
    assert_eq!(open(&world, pendulum(&world))["claims"], json!([]));
}

#[test]
fn a_statement_is_refused_with_the_check_that_failed_or_for_its_source() {
    let world = World::new();
    let input = statement(&world, "Etwas anderes.", WRITTEN);
    let answer = propose(&world.db, &world.env(), input.clone()).expect("an answer");
    assert_eq!(
        answer,
        json!({ "refused": { "kind": "rejected", "check": "quote" } })
    );
    let mut elsewhere = input;
    elsewhere["quotes"][0]["source"] = json!("b.txt");
    let answer = propose(&world.db, &world.env(), elsewhere).expect("an answer");
    assert_eq!(
        answer,
        json!({ "refused": { "kind": "source_not_permitted" } })
    );
    assert_eq!(open(&world, pendulum(&world))["claims"], json!([]));
}
