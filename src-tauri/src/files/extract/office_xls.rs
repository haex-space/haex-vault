//! Whether an `xls` file is safe to hand to calamine. Its reader builds a dense grid between the
//! first and the last cell of every sheet as soon as the workbook opens, and an allocation that
//! fails ends the process. So the file is walked here first, the same way calamine walks it
//! (compound file, `Workbook` stream, one record after the other), and refused when the grids
//! would be too large or a chain of sectors does not end.

/// The most cells the grids of all sheets may have together (about 250 MB).
const MAX_CELLS: u64 = 4_000_000;

/// The most cells a sheet may announce: a whole sheet of this format. Room for them is reserved,
/// not filled.
const MAX_RESERVED: u64 = 65_536 * 256;

/// Entries calamine may reserve for the list of FAT sectors (256 MB, not filled).
const MAX_DIFAT_ROOM: u32 = 1 << 26;

const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
const FIRST_RESERVED: u32 = 0xFFFF_FFFA;
const FIRST_NO_FAT: u32 = 0xFFFF_FFFC;

pub(super) fn bounded(bytes: &[u8]) -> bool {
    workbook(bytes).is_some_and(|stream| grids_fit(&stream))
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn words(bytes: &[u8]) -> impl Iterator<Item = u32> + '_ {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
}

/// The sectors of a compound file or of its mini stream.
struct Sectors<'a> {
    data: &'a [u8],
    size: usize,
}

impl Sectors<'_> {
    fn get(&self, id: u32) -> Option<&[u8]> {
        let start = (id as usize).checked_mul(self.size)?;
        let end = start.saturating_add(self.size).min(self.data.len());
        self.data.get(start..end)
    }

    /// The first `len` bytes of the chain from `id`; `None` when it has more sectors than there
    /// are, so it runs in a circle.
    fn chain(&self, mut id: u32, fat: &[u32], len: usize) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut left = self.data.len() / self.size + 1;
        while id != END_OF_CHAIN {
            left = left.checked_sub(1)?;
            let sector = self.get(id)?;
            out.extend_from_slice(&sector[..sector.len().min(len - out.len())]);
            if out.len() >= len {
                break;
            }
            id = *fat.get(id as usize)?;
        }
        Some(out)
    }
}

/// The workbook stream of the compound file `bytes`.
fn workbook(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.get(..8)? != b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1" {
        return None;
    }
    let size: usize = match u16_at(bytes, 30)? {
        9 => 512,
        12 => 4096,
        _ => return None,
    };
    let sectors = Sectors {
        data: bytes.get(size..)?,
        size,
    };
    let count = sectors.data.len() / size + 1;
    // calamine reserves room for as many entries as these two fields say; the second one it reads
    // across the fields of the mini FAT, so it is large in sound files too.
    if u32_at(bytes, 44)? as usize > count || u32_at(bytes, 62)? > MAX_DIFAT_ROOM {
        return None;
    }
    let mut difat: Vec<u32> = words(bytes.get(76..512)?).collect();
    let mut id = u32_at(bytes, 68)?;
    let mut left = count;
    while id < FIRST_RESERVED {
        left = left.checked_sub(1)?;
        difat.extend(words(sectors.get(id)?));
        id = difat.pop()?;
    }
    let mut fat = Vec::new();
    for (read, id) in difat
        .into_iter()
        .filter(|id| *id < FIRST_NO_FAT)
        .enumerate()
    {
        if read >= count {
            return None;
        }
        fat.extend(words(sectors.get(id)?));
    }
    let entries = sectors.chain(u32_at(bytes, 48)?, &fat, usize::MAX)?;
    // Name, first sector and length of each directory entry, in the order they are stored.
    let entries: Vec<(String, u32, usize)> = entries
        .as_chunks::<128>()
        .0
        .iter()
        .map(|entry| -> Option<(String, u32, usize)> {
            let name: Vec<u16> = (0..32)
                .filter_map(|at| u16_at(entry, at * 2))
                .take_while(|unit| *unit != 0)
                .collect();
            let low = u32_at(entry, 120)? as usize;
            let high = if size == 512 { 0 } else { u32_at(entry, 124)? };
            let len = if high == 0 { low } else { usize::MAX };
            Some((String::from_utf16_lossy(&name), u32_at(entry, 116)?, len))
        })
        .collect::<Option<_>>()?;
    let root = entries.first()?;
    let mini_len = u32_at(bytes, 64)? as usize;
    let (ministream, mini_fat) = if mini_len > 0 {
        let stream = sectors.chain(root.1, &fat, root.2)?;
        let table = sectors.chain(u32_at(bytes, 60)?, &fat, mini_len.saturating_mul(size))?;
        (stream, words(&table).collect())
    } else {
        (Vec::new(), Vec::new())
    };
    let (_, start, len) = ["Workbook", "Book", "WORKBOOK", "BOOK"]
        .iter()
        .find_map(|wanted| entries.iter().find(|entry| entry.0 == *wanted))?;
    if *len < 4096 {
        let mini = Sectors {
            data: &ministream,
            size: 64,
        };
        mini.chain(*start, &mini_fat, *len)
    } else {
        sectors.chain(*start, &fat, *len)
    }
}

/// Walks records without retaining their descriptors. Malformed or truncated records mark the
/// iterator invalid, so callers can reject the workbook after consuming the stream.
struct Records<'a> {
    stream: &'a [u8],
    valid: bool,
    ended: bool,
}

impl<'a> Records<'a> {
    fn new(stream: &'a [u8]) -> Self {
        Self {
            stream,
            valid: true,
            ended: false,
        }
    }
}

impl<'a> Iterator for Records<'a> {
    type Item = (u16, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        if self.ended || self.stream.is_empty() {
            return None;
        }
        let Some(kind) = u16_at(self.stream, 0) else {
            self.valid = false;
            self.ended = true;
            return None;
        };
        let Some(len) = u16_at(self.stream, 2).map(usize::from) else {
            self.valid = false;
            self.ended = true;
            return None;
        };
        let Some(end) = 4usize.checked_add(len) else {
            self.valid = false;
            self.ended = true;
            return None;
        };
        let Some(data) = self.stream.get(4..end) else {
            self.valid = false;
            self.ended = true;
            return None;
        };
        self.stream = &self.stream[end..];
        if kind == 0x000A {
            self.ended = true;
        }
        Some((kind, data))
    }
}

/// The rows and columns cells lie between.
#[derive(Default)]
struct Extent(Option<(u16, u16, u16, u16)>);

impl Extent {
    fn add(&mut self, row: u16, column: u16) {
        let (top, bottom, left, right) = self.0.unwrap_or((row, row, column, column));
        self.0 = Some((
            top.min(row),
            bottom.max(row),
            left.min(column),
            right.max(column),
        ));
    }

    fn cells(&self) -> u64 {
        self.0.map_or(0, |(top, bottom, left, right)| {
            (u64::from(bottom - top) + 1) * (u64::from(right - left) + 1)
        })
    }
}

/// Whether the grids of all sheets of the workbook stream have at most [`MAX_CELLS`] cells.
fn grids_fit(stream: &[u8]) -> bool {
    let mut globals = Records::new(stream);
    let mut total = 0u64;
    // One BoundSheet8 record per sheet, with the place of its substream.
    while let Some((kind, sheet)) = globals.next() {
        if kind != 0x0085 {
            continue;
        }
        let Some(cells) = u32_at(sheet, 0)
            .and_then(|at| stream.get(at as usize..))
            .and_then(sheet_cells)
        else {
            return false;
        };
        total = total.saturating_add(cells);
        if total > MAX_CELLS {
            return false;
        }
    }
    globals.valid
}

/// The cells of the grids of one sheet: values and formulas each have their own.
fn sheet_cells(stream: &[u8]) -> Option<u64> {
    let (mut values, mut formulas) = (Extent::default(), Extent::default());
    // Where the text result of a formula goes.
    let mut formula = (0, 0);
    let mut records = Records::new(stream);
    for (kind, data) in records.by_ref() {
        let at = || -> Option<(u16, u16)> { Some((u16_at(data, 0)?, u16_at(data, 2)?)) };
        match kind {
            // Dimensions: calamine reserves room for the rows and columns it names.
            0x0200 => {
                if reserved(data)? > MAX_RESERVED {
                    return None;
                }
            }
            0x0203 | 0x0204 | 0x00D6 | 0x0205 | 0x027E | 0x00FD => {
                let (row, column) = at()?;
                values.add(row, column);
            }
            0x0207 => values.add(formula.0, formula.1),
            // MulRk: one row, from the first column to the one named at its end.
            0x00BD => {
                let (row, column) = at()?;
                let last = u16_at(data, data.len().checked_sub(2)?)?;
                if last < column {
                    return None;
                }
                values.add(row, column);
                values.add(row, last);
            }
            0x0006 => {
                formula = at()?;
                values.add(formula.0, formula.1);
                formulas.add(formula.0, formula.1);
            }
            _ => {}
        }
    }
    records
        .valid
        .then_some(values.cells().saturating_add(formulas.cells()))
}

/// The cells calamine reserves for a Dimensions record; `None` for one it computes wrong.
fn reserved(data: &[u8]) -> Option<u64> {
    let (first_row, end_row, first_column, end_column) = match data.len() {
        10 => (
            u32::from(u16_at(data, 0)?),
            u32::from(u16_at(data, 2)?),
            u16_at(data, 4)?,
            u16_at(data, 6)?,
        ),
        14 => (
            u32_at(data, 0)?,
            u32_at(data, 4)?,
            u16_at(data, 8)?,
            u16_at(data, 10)?,
        ),
        _ => return None,
    };
    let first_column = if first_column > 0xFF || end_column < first_column {
        0
    } else {
        first_column
    };
    if end_row == 0 || end_column == 0 {
        return Some(1);
    }
    let rows = u64::from(end_row.checked_sub(first_row)?);
    Some(rows.saturating_mul(u64::from(end_column - first_column)))
}
