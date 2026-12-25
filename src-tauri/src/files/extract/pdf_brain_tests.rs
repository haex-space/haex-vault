//! The brain's PDF entry point (haex-brain T064): haex-brain's per-page extraction with its
//! extractor version, the whole text, page starts, and a limit of its own; the agent path keeps
//! its limits.

use brain_sources::pdf_port::NATIVE_EXTRACTOR_VERSION;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

use super::pdf::{brain_text, BrainPdfError, BRAIN_INPUT_LIMIT};
use super::{from_bytes, Extracted, TEXT_CHARS};

/// haex-brain's T063n fixture: two pages whose lines after the first use `'` and `"`.
const FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/files/next-line-operators.pdf");
/// The text haex-brain commits for that fixture, byte for byte.
const FIXTURE_TEXT: &str = include_str!("../../../tests/fixtures/files/next-line-operators.txt");

/// A PDF with one page per entry of `pages`, each line set in Helvetica.
fn pdf(pages: &[Vec<String>]) -> Vec<u8> {
    let contents = pages.iter().map(|lines| {
        let mut operations = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 8.into()]),
            Operation::new("TL", vec![10.into()]),
            Operation::new("Td", vec![20.into(), 820.into()]),
        ];
        for line in lines {
            operations.push(Operation::new(
                "Tj",
                vec![Object::string_literal(line.as_str())],
            ));
            operations.push(Operation::new("T*", vec![]));
        }
        operations.push(Operation::new("ET", vec![]));
        Content { operations }.encode().expect("content")
    });
    pdf_of_contents(contents)
}

/// A PDF with one page per content stream, written as given, with Helvetica as font `F1`.
pub(super) fn pdf_of_contents(contents: impl IntoIterator<Item = Vec<u8>>) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let resources_id = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font_id } });
    let mut kids = Vec::new();
    for content in contents {
        let content_id = doc.add_object(Stream::new(dictionary! {}, content));
        kids.push(Object::from(doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
        })));
    }
    let count = i64::try_from(kids.len()).expect("page count");
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => count,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("save");
    bytes
}

/// Pages of numbered lines, 100 characters each, the last line marked.
fn long_pages(pages: usize, lines: usize) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = (0..pages)
        .map(|page| {
            (0..lines)
                .map(|line| format!("{page:03}-{line:03} {}", "x".repeat(92)))
                .collect()
        })
        .collect();
    if let Some(last) = out.last_mut().and_then(|page| page.last_mut()) {
        *last = "THE LAST LINE".to_owned();
    }
    out
}

#[test]
fn the_extractor_version_is_haex_brains_and_stable() {
    assert_eq!(
        NATIVE_EXTRACTOR_VERSION,
        "pdf-text/3 (pdf-extract 0.12 per page on lopdf 0.42, ' and \" spelled out)"
    );
    let text = brain_text(FIXTURE).expect("text");
    assert_eq!(text.extractor_version, NATIVE_EXTRACTOR_VERSION);
}

#[test]
fn the_fixture_gives_haex_brains_committed_text() {
    let text = brain_text(FIXTURE).expect("text");
    assert_eq!(text.text, FIXTURE_TEXT);
}

#[test]
fn the_page_starts_match_the_page_count() {
    let text = brain_text(FIXTURE).expect("text");
    text.check_pages().expect("valid page starts");
    let pages = Document::load_mem(FIXTURE).expect("pdf").get_pages().len();
    assert_eq!(pages, 2);
    assert_eq!(text.page_count(), Some(pages));
    let second = text.page_starts.as_ref().expect("page starts")[1];
    assert!(text.text[..second].contains("nicht zur Zeit."));
    assert!(text.text[second..]
        .trim_start()
        .starts_with("The speed of light"));
}

#[test]
fn a_text_over_the_agent_limit_comes_whole_to_the_brain_and_cut_to_agents() {
    let bytes = pdf(&long_pages(30, 80));
    let text = brain_text(&bytes).expect("text");
    assert!(text.text.chars().count() > TEXT_CHARS);
    assert!(text.text.contains("THE LAST LINE"));
    assert_eq!(text.page_count(), Some(30));
    text.check_pages().expect("valid page starts");
    match from_bytes("lang.pdf", &bytes) {
        Extracted::Text { text, truncated } => {
            assert!(truncated);
            assert_eq!(text.chars().count(), TEXT_CHARS);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_file_over_the_brain_limit_is_refused_with_limit_and_size() {
    let size = BRAIN_INPUT_LIMIT + 1;
    let bytes = vec![0u8; usize::try_from(size).expect("fits")];
    let error = brain_text(&bytes).expect_err("refused");
    assert_eq!(
        error,
        BrainPdfError::TooLarge {
            limit: BRAIN_INPUT_LIMIT,
            size
        }
    );
    let message = error.to_string();
    assert!(message.contains(&size.to_string()), "{message}");
    assert!(
        message.contains(&BRAIN_INPUT_LIMIT.to_string()),
        "{message}"
    );
}

#[test]
fn bytes_that_are_no_pdf_fail_as_an_extraction() {
    assert!(matches!(
        brain_text(b"not a pdf"),
        Err(BrainPdfError::Extraction(_))
    ));
}
