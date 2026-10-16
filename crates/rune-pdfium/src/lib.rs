//! `rune-pdfium`
//! Thin, safe abstraction over Google Chrome's PDFium library.

use thiserror::Error;

#[derive(Error, Debug)]
pub enum PdfiumError {
    #[error("Failed to load PDF library: {0}")]
    LibraryLoad(String),
    #[error("Failed to open document: {0}")]
    DocumentOpen(String),
    #[error("Page index {0} out of bounds")]
    PageOutOfBounds(usize),
}

pub struct PdfiumContext {
    _initialized: bool,
}

impl PdfiumContext {
    pub fn new() -> Result<Self, PdfiumError> {
        Ok(Self { _initialized: true })
    }
}
