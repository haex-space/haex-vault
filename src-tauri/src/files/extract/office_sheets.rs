//! Text of spreadsheets, cell by cell as they are written. A dense grid between far-apart cells of
//! a tiny file would take all memory, so only `xls`, whose reader offers nothing else, builds one,
//! and only after [`xls_bound`] has found its size.

use std::io::Cursor;

use calamine::{Data, Reader};
use quick_xml::events::{BytesStart, Event};
use quick_xml::XmlVersion;

use super::super::{limited, Extracted, NOTE_UNREADABLE, TEXT_CHARS};
use super::{push_reference, zip_part};

/// Bytes of text after which nothing more is read: more than [`TEXT_CHARS`] characters.
const ENOUGH: usize = TEXT_CHARS * 4;

/// The most columns of a sheet.
const MAX_COLUMNS: usize = 16_384;

/// Every sheet under `## <name>`, its rows one per line, cells separated by tabs.
pub(in super::super) fn sheets(bytes: &[u8]) -> Extracted {
    let text = match zip::ZipArchive::new(Cursor::new(bytes)) {
        Ok(archive) if archive.index_for_name("content.xml").is_some() => {
            zip_part(bytes, "content.xml").and_then(|xml| ods(&xml))
        }
        Ok(_) => xlsx(bytes).or_else(|| xlsb(bytes)),
        Err(_) => xls(bytes),
    };
    text.map_or(Extracted::NoText(NOTE_UNREADABLE), limited)
}

/// The reader of a format that hands out one cell after the other.
macro_rules! streamed {
    ($read:ident, $format:ident) => {
        fn $read(bytes: &[u8]) -> Option<String> {
            let mut workbook = calamine::$format::new(Cursor::new(bytes)).ok()?;
            let mut out = String::new();
            for name in workbook.sheet_names() {
                let Ok(mut reader) = workbook.worksheet_cells_reader(&name) else {
                    continue;
                };
                out.push_str(&format!("## {name}\n"));
                let first_column = reader.dimensions().start.1;
                cells(&mut out, first_column, || {
                    let cell = reader.next_cell().ok()??;
                    Some((cell.get_position(), Data::from(cell.get_value().clone())))
                });
                out.push('\n');
            }
            Some(out)
        }
    };
}

streamed!(xlsx, Xlsx);
streamed!(xlsb, Xlsb);

/// Appends the cells of one sheet in the order they come, rows without cells left out.
fn cells(
    out: &mut String,
    first_column: u32,
    mut next: impl FnMut() -> Option<((u32, u32), Data)>,
) {
    let mut last: Option<(u32, u32)> = None;
    while out.len() <= ENOUGH {
        let Some(((row, column), value)) = next() else {
            break;
        };
        if value == Data::Empty {
            continue;
        }
        let from = match last {
            Some((last_row, last_column)) if last_row == row => last_column,
            Some(_) => {
                out.push('\n');
                first_column
            }
            None => first_column,
        };
        // The reader takes any column a file names, also one far beyond a sheet.
        let tabs = (column.saturating_sub(from) as usize).min(MAX_COLUMNS);
        out.extend(std::iter::repeat_n('\t', tabs));
        out.push_str(&value.to_string());
        last = Some((row, column));
    }
    if last.is_some() {
        out.push('\n');
    }
}

fn xls(bytes: &[u8]) -> Option<String> {
    if !xls_bound::bounded(bytes) {
        return None;
    }
    let mut workbook = calamine::Xls::new(Cursor::new(bytes)).ok()?;
    let mut out = String::new();
    for name in workbook.sheet_names() {
        let Ok(range) = workbook.worksheet_range(&name) else {
            continue;
        };
        out.push_str(&format!("## {name}\n"));
        for row in range.rows() {
            if out.len() > ENOUGH {
                return Some(out);
            }
            let cells: Vec<String> = row.iter().map(ToString::to_string).collect();
            out.push_str(cells.join("\t").trim_end());
            out.push('\n');
        }
        out.push('\n');
    }
    Some(out)
}

#[path = "office_xls.rs"]
mod xls_bound;

fn attribute(element: &BytesStart<'_>, name: &str) -> Option<String> {
    let found = element.try_get_attribute(name).ok()??;
    let value = found
        .decoded_and_normalized_value(XmlVersion::Implicit1_0, element.decoder())
        .ok()?;
    Some(value.into_owned())
}

pub(super) fn repeats(element: &BytesStart<'_>, name: &str) -> usize {
    attribute(element, name)
        .and_then(|count| count.parse().ok())
        .unwrap_or(1)
}

/// The cell of an ods that is being read.
struct Cell {
    repeats: usize,
    /// A number, date or truth value, which stands for the shown text.
    value: Option<String>,
    text: String,
}

impl Cell {
    fn of(element: &BytesStart<'_>) -> Self {
        let value = [
            "office:value",
            "office:date-value",
            "office:time-value",
            "office:boolean-value",
            "office:string-value",
        ]
        .iter()
        .find_map(|name| attribute(element, name));
        Self {
            repeats: repeats(element, "table:number-columns-repeated"),
            value,
            text: String::new(),
        }
    }

    /// `<text:s text:c="3"/>` stands for three spaces.
    fn push_spaces(&mut self, element: &BytesStart<'_>) {
        let room = ENOUGH.saturating_sub(self.text.len());
        let count = repeats(element, "text:c").min(room);
        self.text.extend(std::iter::repeat_n(' ', count));
    }
}

/// The row of an ods that is being read.
#[derive(Default)]
struct Row {
    text: String,
    /// The column of the next cell, and of the last written one.
    column: usize,
    written: usize,
}

impl Row {
    fn push(&mut self, cell: Cell) {
        let text = cell.value.unwrap_or(cell.text);
        let end = self.column.saturating_add(cell.repeats).min(MAX_COLUMNS);
        if !text.is_empty() {
            while self.column < end && self.text.len() <= ENOUGH {
                self.text
                    .extend(std::iter::repeat_n('\t', self.column - self.written));
                self.text.push_str(&text);
                self.written = self.column;
                self.column += 1;
            }
        }
        self.column = end;
    }
}

/// The sheets of the `content.xml` of an ods; `None` without a table.
fn ods(xml: &[u8]) -> Option<String> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut out = String::new();
    let mut tables = 0usize;
    let mut row = Row::default();
    let mut row_repeats = 1;
    let mut cell: Option<Cell> = None;
    let mut in_paragraph = false;
    while out.len() <= ENOUGH {
        match reader.read_event_into(&mut buf).ok()? {
            Event::Start(element) => match element.name().as_ref() {
                b"table:table" => {
                    if tables > 0 {
                        out.push('\n');
                    }
                    tables += 1;
                    let name = attribute(&element, "table:name").unwrap_or_default();
                    out.push_str(&format!("## {name}\n"));
                }
                b"table:table-row" => {
                    row = Row::default();
                    row_repeats = repeats(&element, "table:number-rows-repeated");
                }
                b"table:table-cell" | b"table:covered-table-cell" => {
                    cell = Some(Cell::of(&element));
                }
                b"text:s" => {
                    if let Some(cell) = cell.as_mut() {
                        cell.push_spaces(&element);
                    }
                }
                b"text:p" => {
                    in_paragraph = true;
                    if let Some(cell) = cell.as_mut().filter(|cell| !cell.text.is_empty()) {
                        cell.text.push(' ');
                    }
                }
                _ => {}
            },
            Event::Empty(element) => match element.name().as_ref() {
                b"table:table-cell" | b"table:covered-table-cell" => {
                    row.push(Cell::of(&element));
                }
                b"text:s" => {
                    if let Some(cell) = cell.as_mut() {
                        cell.push_spaces(&element);
                    }
                }
                b"text:tab" | b"text:line-break" => {
                    if let Some(cell) = cell.as_mut() {
                        cell.text.push(' ');
                    }
                }
                _ => {}
            },
            Event::Text(text) if in_paragraph => {
                if let Some(cell) = cell.as_mut() {
                    cell.text.push_str(&text.decode().ok()?);
                }
            }
            Event::GeneralRef(reference) if in_paragraph => {
                if let Some(cell) = cell.as_mut() {
                    push_reference(&mut cell.text, &reference)?;
                }
            }
            Event::End(element) => match element.name().as_ref() {
                b"text:p" => in_paragraph = false,
                b"table:table-cell" | b"table:covered-table-cell" => {
                    if let Some(done) = cell.take() {
                        row.push(done);
                    }
                }
                b"table:table-row" if !row.text.is_empty() => {
                    for _ in 0..row_repeats {
                        if out.len() > ENOUGH {
                            break;
                        }
                        out.push_str(&row.text);
                        out.push('\n');
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    (tables > 0).then_some(out)
}
