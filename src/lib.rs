//! Ultra-light document reader: text and positions from PDF pages that carry
//! text, OCR for scanned pages, PNG and JPEG.

mod image;
mod layout;
mod ocr;
mod pdf;
#[cfg(target_arch = "wasm32")]
mod wasm;

use std::fmt;

pub use image::Image;
pub use ocr::Ocr;

/// Where the text of a page came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The PDF's own text: exact.
    Text,
    /// Recognized from pixels: may contain mistakes.
    Ocr,
    /// The PDF's own text, plus OCR of the pictures on the page. A span with
    /// confidence 1 is exact.
    Mixed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The PDF's text when the page has it, and OCR for what is only in pictures.
    #[default]
    Auto,
    /// Never run OCR; a scanned page comes back empty.
    Text,
    /// Always run OCR.
    Ocr,
}

/// A run of text without wide gaps: a phrase or a table cell.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    /// `[x0, y0, x1, y1]`, origin at the top left, in the units of the page size.
    pub bbox: [f32; 4],
    /// 1 for PDF text; the mean character probability for OCR.
    pub confidence: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// Points for a PDF, pixels for an image.
    pub width: f32,
    pub height: f32,
    pub source: Source,
    /// Top to bottom; the spans of a line go left to right.
    pub lines: Vec<Vec<Span>>,
}

impl Page {
    /// One line of text per line, with two spaces between spans.
    pub fn text(&self) -> String {
        let lines: Vec<String> = self
            .lines
            .iter()
            .map(|line| {
                let spans: Vec<&str> = line.iter().map(|span| span.text.as_str()).collect();
                spans.join("  ")
            })
            .collect();
        lines.join("\n")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    UnsupportedFormat,
    InvalidPdf,
    /// The PDF needs a password, or the one given is wrong.
    Password,
    InvalidImage(String),
    /// The image has more than [`MAX_PIXELS`].
    TooLarge,
    NoSuchPage(usize),
    Model(String),
}

/// Larger images are rejected before they are decoded.
pub const MAX_PIXELS: usize = 60_000_000;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedFormat => write!(f, "unsupported format: expected PDF, PNG or JPEG"),
            Self::InvalidPdf => write!(f, "invalid PDF"),
            Self::Password => write!(f, "the PDF needs a valid password"),
            Self::InvalidImage(detail) => write!(f, "invalid image: {detail}"),
            Self::TooLarge => write!(f, "the image has more than {MAX_PIXELS} pixels"),
            Self::NoSuchPage(index) => write!(f, "page {index} does not exist"),
            Self::Model(detail) => write!(f, "OCR model: {detail}"),
        }
    }
}

impl std::error::Error for Error {}

enum Content {
    Pdf(Box<hayro::hayro_syntax::Pdf>),
    Image(Image),
}

pub struct Document(Content);

impl Document {
    /// Opens a PDF, PNG or JPEG, told apart by their content.
    pub fn open(data: Vec<u8>, password: &str) -> Result<Self, Error> {
        // Some generators write bytes before the PDF header; readers accept up to 1 KiB.
        let head = &data[..data.len().min(1024)];
        if data.starts_with(b"\x89PNG") {
            Image::from_png(&data).map(Content::Image)
        } else if data.starts_with(&[0xff, 0xd8]) {
            Image::from_jpeg(&data).map(Content::Image)
        } else if head.windows(5).any(|window| window == b"%PDF-") {
            pdf::open(data, password).map(|pdf| Content::Pdf(Box::new(pdf)))
        } else {
            Err(Error::UnsupportedFormat)
        }
        .map(Self)
    }

    pub fn page_count(&self) -> usize {
        match &self.0 {
            Content::Pdf(pdf) => pdf.pages().len(),
            Content::Image(_) => 1,
        }
    }

    /// Reads one page; `index` starts at 0.
    pub fn read_page(&self, index: usize, mode: Mode, ocr: &Ocr) -> Result<Page, Error> {
        match &self.0 {
            Content::Pdf(pdf) => {
                let page = pdf.pages().get(index).ok_or(Error::NoSuchPage(index))?;
                let (width, height) = page.render_dimensions();
                let text = (mode != Mode::Ocr).then(|| pdf::read_text(page));
                if let Some(text) = &text
                    && (mode == Mode::Text || !text.needs_ocr() && text.pictures.is_empty())
                {
                    let lines = text.lines.clone();
                    return Ok(Page { width, height, source: Source::Text, lines });
                }
                let (image, scale) = pdf::rasterize(page)?;
                let mut lines = ocr.recognize(&image)?;
                for value in lines.iter_mut().flatten().flat_map(|span| &mut span.bbox) {
                    *value /= scale;
                }
                if let Some(text) = text.filter(|text| !text.needs_ocr()) {
                    let (lines, source) = text.with_pictures(lines);
                    return Ok(Page { width, height, source, lines });
                }
                Ok(Page { width, height, source: Source::Ocr, lines })
            }
            Content::Image(_) if index > 0 => Err(Error::NoSuchPage(index)),
            Content::Image(image) => Ok(Page {
                width: image.width() as f32,
                height: image.height() as f32,
                source: Source::Ocr,
                lines: if mode == Mode::Text { vec![] } else { ocr.recognize(image)? },
            }),
        }
    }
}
