//! Text of a PDF with `pdf-extract` (research R8). A file encrypted without a user password is
//! opened with the empty one. A document whose pages hold almost no text has no text layer: a scan.
//!
//! pdf-extract 0.12 only knows the text operators `Tj`, `TJ` and `T*`; the "next line and show"
//! operators `'` and `"`, which Ghostscript writes for every line after the first, are spelled out
//! into those before the text is read, or all such lines would be missing.
//!
//! Both paths take their text from haex-brain's per-page extraction, so a PDF gives the same text
//! to agents, to the brain and to the brain CLI. That routine also leaves out inline images while
//! it spells out, since lopdf cannot write them back as inline images and pdf-extract would fail
//! on the page. The brain takes the whole text with page starts and extractor version through
//! [`brain_text`]; agents get it through [`text`], under their own limits and notes.

use brain_core::error::PortError;
use brain_core::ports::PdfText;
use brain_sources::pdf_port::extract_pdf_text;

use super::{limited, Extracted, NOTE_SCANNED, NOTE_UNREADABLE};

/// The largest PDF the brain takes text from: room for the PDF of about 100 MB that haex-brain's
/// SC-039 names. The agents' [`super::INPUT_LIMIT`] does not apply.
pub const BRAIN_INPUT_LIMIT: u64 = 128 * 1024 * 1024;

/// Why the brain gets no text from a PDF.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BrainPdfError {
    #[error("the PDF has {size} bytes, more than the brain's limit of {limit} bytes")]
    TooLarge { limit: u64, size: u64 },
    #[error(transparent)]
    Extraction(#[from] PortError),
}

/// The whole text of a PDF for the brain, never cut at [`super::TEXT_CHARS`], with the extractor
/// version and the byte offset of each page start (haex-brain FR-037, FR-052). A file over
/// [`BRAIN_INPUT_LIMIT`] is refused unread.
pub fn brain_text(bytes: &[u8]) -> Result<PdfText, BrainPdfError> {
    let size = bytes.len() as u64;
    if size > BRAIN_INPUT_LIMIT {
        return Err(BrainPdfError::TooLarge {
            limit: BRAIN_INPUT_LIMIT,
            size,
        });
    }
    Ok(extract_pdf_text(bytes)?)
}

/// Fewer visible characters per page than this: no text layer.
const SCANNED_PER_PAGE: usize = 16;

pub(super) fn text(bytes: &[u8]) -> Extracted {
    let pdf = match extract_pdf_text(bytes) {
        Ok(pdf) => pdf,
        Err(error) => {
            log::info!("files: no text from a PDF: {error}");
            return Extracted::NoText(NOTE_UNREADABLE);
        }
    };
    let visible = pdf.text.chars().filter(|c| !c.is_whitespace()).count();
    if visible < SCANNED_PER_PAGE * pdf.page_count().unwrap_or(0).max(1) {
        return Extracted::NoText(NOTE_SCANNED);
    }
    limited(pdf.text)
}
