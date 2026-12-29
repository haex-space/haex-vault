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

/// An xls of one sheet "Weit" with the records `cells`: a compound file whose second sector is the
/// directory and whose eight sectors after it are the workbook stream.
fn xls(cells: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let record = |kind: u16, data: &[u8]| {
        let mut out = kind.to_le_bytes().to_vec();
        out.extend((data.len() as u16).to_le_bytes());
        out.extend(data);
        out
    };
    let bof = record(0x0809, &[0, 6, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let sheet_at = (bof.len() + 4 + 12 + 4) as u32;
    let mut bound = sheet_at.to_le_bytes().to_vec();
    bound.extend([0, 0, 4, 0]);
    bound.extend(b"Weit");
    let mut stream = [bof.clone(), record(0x0085, &bound), record(0x000A, &[])].concat();
    stream.extend(&bof);
    for (kind, data) in cells {
        stream.extend(record(*kind, data));
    }
    stream.extend(record(0x000A, &[]));
    stream.resize(4096, 0);

    let mut header = vec![0u8; 512];
    header[..8].copy_from_slice(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1");
    for (at, value) in [
        (24, 0x0003_003E_u32),
        (28, 0x0009_FFFE),
        (32, 6),
        (44, 1),
        (48, 1),
    ] {
        header[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    for (at, value) in [(56, 4096_u32), (60, 0xFFFF_FFFE), (68, 0xFFFF_FFFE)] {
        header[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    header[76..].fill(0xFF);
    header[76..80].fill(0);
    let mut fat = [0xFFFF_FFFD_u32, 0xFFFF_FFFE].to_vec();
    fat.extend(3..10);
    fat.push(0xFFFF_FFFE);
    fat.resize(128, 0xFFFF_FFFF);
    let mut directory = vec![0u8; 512];
    for (index, (name, start, len)) in [
        ("Root Entry", 0xFFFF_FFFE_u32, 0_u32),
        ("Workbook", 2, 4096),
    ]
    .iter()
    .enumerate()
    {
        let entry = &mut directory[index * 128..(index + 1) * 128];
        for (at, unit) in name.encode_utf16().enumerate() {
            entry[at * 2..at * 2 + 2].copy_from_slice(&unit.to_le_bytes());
        }
        entry[116..120].copy_from_slice(&start.to_le_bytes());
        entry[120..124].copy_from_slice(&len.to_le_bytes());
    }
    let fat: Vec<u8> = fat.into_iter().flat_map(u32::to_le_bytes).collect();
    [header, fat, directory, stream].concat()
}

fn number(row: u16, column: u16, value: f64) -> (u16, Vec<u8>) {
    let mut data = [row, column, 0].map(u16::to_le_bytes).concat();
    data.extend(value.to_le_bytes());
    (0x0203, data)
}

#[test]
fn an_old_spreadsheet_is_read() {
    let bytes = xls(&[number(0, 0, 1.0), number(0, 1, 2.0)]);
    assert_eq!(
        text(from_bytes("x.xls", &bytes)).trim_end(),
        "## Weit\n1\t2"
    );
}

#[test]
fn an_old_spreadsheet_whose_grid_would_not_fit_gets_a_note() {
    let far = xls(&[number(0, 0, 1.0), number(u16::MAX, 255, 2.0)]);
    // Dimensions that name more rows than any sheet has.
    let mut dimensions = [0u32, u32::MAX].map(u32::to_le_bytes).concat();
    dimensions.extend([0u16, 256, 0].map(u16::to_le_bytes).concat());
    let named = xls(&[(0x0200, dimensions), number(0, 0, 1.0)]);
    for bytes in [far, named] {
        assert_eq!(
            from_bytes("x.xls", &bytes),
            Extracted::NoText(NOTE_UNREADABLE)
        );
    }
}

#[test]
fn a_reversed_mulrk_range_is_refused_before_calamine_reads_it() {
    let mut reversed = vec![0u8; 12];
    reversed[2..4].copy_from_slice(&u16::MAX.to_le_bytes());
    reversed[10..12].copy_from_slice(&37u16.to_le_bytes());
    assert_eq!(
        from_bytes("x.xls", &xls(&[(0x00BD, reversed)])),
        Extracted::NoText(NOTE_UNREADABLE)
    );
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
