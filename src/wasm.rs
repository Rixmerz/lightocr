//! The ABI used by `npm/`. One instance holds one reader and one open document.
//! Buffers passed in come from `alloc` and are freed here.

use std::cell::RefCell;

use crate::{Document, Error, Mode, Ocr, Page, Source};

#[derive(Default)]
struct State {
    ocr: Option<Ocr>,
    document: Option<Document>,
    output: String,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// # Safety
/// `pointer` must come from `alloc(len)` and not be used again.
unsafe fn take(pointer: *mut u8, len: usize) -> Vec<u8> {
    unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(pointer, len)) }.into_vec()
}

/// Runs `action` and leaves its JSON, or the error, in the output buffer.
fn answer(action: impl FnOnce(&mut State) -> Result<String, Error>) -> bool {
    STATE.with_borrow_mut(|state| {
        let result = action(state);
        let ok = result.is_ok();
        state.output = result.unwrap_or_else(|error| {
            let code = match &error {
                Error::UnsupportedFormat => "UNSUPPORTED_FORMAT",
                Error::InvalidPdf => "INVALID_PDF",
                Error::Password => "PASSWORD",
                Error::InvalidImage(_) => "INVALID_IMAGE",
                Error::TooLarge => "TOO_LARGE",
                Error::NoSuchPage(_) => "NO_SUCH_PAGE",
                Error::Model(_) => "MODEL",
            };
            format!("{{\"code\":\"{code}\",\"message\":{}}}", json_string(&error.to_string()))
        });
        ok
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn output_pointer() -> *const u8 {
    STATE.with_borrow(|state| state.output.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn output_len() -> usize {
    STATE.with_borrow(|state| state.output.len())
}

/// # Safety
/// Every pointer must come from `alloc` with its length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn init(
    detector: *mut u8,
    detector_len: usize,
    recognizer: *mut u8,
    recognizer_len: usize,
    characters: *mut u8,
    characters_len: usize,
) -> bool {
    let (detector, recognizer, characters) = unsafe {
        (take(detector, detector_len), take(recognizer, recognizer_len), take(characters, characters_len))
    };
    answer(|state| {
        let characters = String::from_utf8_lossy(&characters);
        state.ocr = Some(Ocr::new(detector, recognizer, &characters)?);
        Ok(String::new())
    })
}

/// Leaves the number of pages in the output.
///
/// # Safety
/// Every pointer must come from `alloc` with its length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn open(data: *mut u8, len: usize, password: *mut u8, password_len: usize) -> bool {
    let (data, password) = unsafe { (take(data, len), take(password, password_len)) };
    answer(|state| {
        state.document = None;
        let document = Document::open(data, &String::from_utf8_lossy(&password))?;
        let pages = document.page_count().to_string();
        state.document = Some(document);
        Ok(pages)
    })
}

/// `mode`: 0 auto, 1 text, 2 ocr. Leaves the page in the output.
#[unsafe(no_mangle)]
pub extern "C" fn read_page(index: usize, mode: u32) -> bool {
    answer(|state| {
        let mode = match mode {
            1 => Mode::Text,
            2 => Mode::Ocr,
            _ => Mode::Auto,
        };
        let (Some(document), Some(ocr)) = (&state.document, &state.ocr) else {
            return Err(Error::NoSuchPage(index));
        };
        document.read_page(index, mode, ocr).map(|page| page_json(&page))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn close() {
    STATE.with_borrow_mut(|state| {
        state.document = None;
        state.output = String::new();
    });
}

fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn page_json(page: &Page) -> String {
    let source = match page.source {
        Source::Text => "text",
        Source::Ocr => "ocr",
        Source::Mixed => "mixed",
    };
    let lines: Vec<String> = page
        .lines
        .iter()
        .map(|line| {
            let spans: Vec<String> = line
                .iter()
                .map(|span| {
                    let [x0, y0, x1, y1] = span.bbox;
                    format!(
                        "{{\"text\":{},\"bbox\":[{x0:.1},{y0:.1},{x1:.1},{y1:.1}],\"confidence\":{:.3}}}",
                        json_string(&span.text),
                        span.confidence
                    )
                })
                .collect();
            format!("[{}]", spans.join(","))
        })
        .collect();
    format!(
        "{{\"source\":\"{source}\",\"width\":{:.1},\"height\":{:.1},\"text\":{},\"lines\":[{}]}}",
        page.width,
        page.height,
        json_string(&page.text()),
        lines.join(",")
    )
}
