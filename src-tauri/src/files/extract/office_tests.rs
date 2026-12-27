//! Text of office documents for agents (research R8): docx and odt paragraph by paragraph,
//! spreadsheets sheet by sheet with their names, and broken files.

use std::io::Write;

use super::{from_bytes, Extracted, NOTE_FORMAT, NOTE_UNREADABLE};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/files/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("fixture")
}

fn text(extracted: Extracted) -> String {
    match extracted {
        Extracted::Text { text, .. } => text,
        Extracted::NoText(note) => panic!("no text: {note}"),
    }
}

#[test]
fn word_and_writer_documents_keep_their_paragraphs() {
    for name in ["mietvertrag.docx", "mietvertrag.odt"] {
        let text = text(from_bytes(name, &fixture(name)));
        assert_eq!(
            text.trim(),
            "Mietvertrag Wohnung 3\nDie Miete beträgt 850 Euro im Monat.",
            "{name}"
        );
    }
}

#[test]
fn spreadsheets_name_each_sheet() {
    for name in ["tabelle.xlsx", "tabelle.ods"] {
        let text = text(from_bytes(name, &fixture(name)));
        let einnahmen = text.find("## Einnahmen").expect(name);
        let ausgaben = text.find("## Ausgaben").expect(name);
        assert!(einnahmen < ausgaben, "{name}: {text}");
        assert!(
            text.contains("Monat\tBetrag\nJanuar\t1200"),
            "{name}: {text}"
        );
        assert!(text.contains("Miete\t850"), "{name}: {text}");
    }
}

#[test]
fn entities_tabs_and_breaks_of_a_docx_are_text() {
    let bytes = zipped(&[(
        "word/document.xml",
        r#"<?xml version="1.0"?><w:document xmlns:w="w"><w:body>
<w:p><w:r><w:t>A &amp; B</w:t><w:tab/><w:t>&#228;</w:t><w:br/><w:t xml:space="preserve"> C</w:t></w:r></w:p>
<w:p><w:r><w:instrText>PAGE</w:instrText><w:t>D</w:t></w:r></w:p></w:body></w:document>"#,
    )]);
    assert_eq!(text(from_bytes("x.docx", &bytes)), "A & B\tä\n C\nD\n");
}

#[test]
fn broken_documents_and_unknown_formats_get_a_note() {
    for name in ["x.docx", "x.odt", "x.xlsx", "x.ods"] {
        assert_eq!(
            from_bytes(name, b"PK not really a zip"),
            Extracted::NoText(NOTE_UNREADABLE),
            "{name}"
        );
    }
    assert_eq!(
        from_bytes("alt.doc", b"whatever"),
        Extracted::NoText(NOTE_FORMAT)
    );
}

fn zipped(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut bytes));
    for (name, body) in parts {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("entry");
        zip.write_all(body.as_bytes()).expect("write");
    }
    zip.finish().expect("finish");
    bytes
}

/// An xlsx of one sheet "Weit" with the rows `rows`.
fn wide_xlsx(rows: &str) -> Vec<u8> {
    let sheet = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#
    );
    zipped(&[
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
        ),
        (
            "xl/workbook.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Weit" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        ("xl/worksheets/sheet1.xml", &sheet),
    ])
}

#[test]
fn far_apart_cells_of_a_spreadsheet_are_read_without_the_grid_between_them() {
    let bytes = wide_xlsx(
        r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="1048576"><c r="XFD1048576"><v>2</v></c></row>"#,
    );
    let text = text(from_bytes("x.xlsx", &bytes));
    assert!(text.starts_with("## Weit\n1\n\t"), "{:?}", &text[..20]);
    assert_eq!(text.trim_end().len(), "## Weit\n1\n".len() + 16_383 + 1);
}

#[test]
fn a_column_beyond_any_sheet_is_not_padded_up_to() {
    let bytes = wide_xlsx(r#"<row r="1"><c r="ZZZZZZ1"><v>2</v></c></row>"#);
    let text = text(from_bytes("x.xlsx", &bytes));
    assert_eq!(text.trim_end().len(), "## Weit\n".len() + 16_384 + 1);
}

#[test]
fn repeated_cells_of_an_ods_stop_at_the_text_limit() {
    let bytes = zipped(&[(
        "content.xml",
        r#"<office:document-content><table:table table:name="A &amp; B"><table:table-row table:number-rows-repeated="1048576"><table:table-cell table:number-columns-repeated="16384" office:value="7"><text:p>7 EUR</text:p></table:table-cell></table:table-row></table:table></office:document-content>"#,
    )]);
    let Extracted::Text { text, truncated } = from_bytes("x.ods", &bytes) else {
        panic!("no text");
    };
    assert!(truncated);
    assert!(text.starts_with("## A & B\n7\t7\t7"));
}

#[test]
fn an_ods_cell_is_read_from_its_attributes_and_keeps_its_spaces() {
    let bytes = zipped(&[(
        "content.xml",
        r#"<office:document-content><table:table table:name="A"><table:table-row><table:table-cell office:value="7"/><table:table-cell table:number-columns-repeated="2"/><table:table-cell office:string-value="nur hier"/><table:table-cell><text:p>a<text:s text:c="3"/>b<text:s></text:s>c</text:p></table:table-cell></table:table-row></table:table></office:document-content>"#,
    )]);
    assert_eq!(
        text(from_bytes("x.ods", &bytes)).trim_end(),
        "## A\n7\t\t\tnur hier\ta   b c"
    );
}
