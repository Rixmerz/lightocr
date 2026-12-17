use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

use lightocr::{Document, Error, Mode, Ocr, Page, Source};

static OCR: LazyLock<Ocr> = LazyLock::new(|| {
    let model = |name: &str| fs::read(root().join("models").join(name)).unwrap();
    let characters = String::from_utf8(model("ppocrv6_tiny_dict.txt")).unwrap();
    Ocr::new(model("pp-ocrv6_tiny_det.onnx"), model("pp-ocrv6_tiny_rec.onnx"), &characters).unwrap()
});

const TABLE: [&str; 9] = [
    "Convenio de Comisión 6627",
    "Bogotá",
    "8,16%",
    "$1.063.424",
    "06/11/2028",
    "Ñuñoa",
    "3,64%",
    "$1.383.299",
    "19AUG27",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixture(name: &str) -> Vec<u8> {
    fs::read(root().join("tests/fixtures").join(name)).unwrap()
}

fn read(name: &str, mode: Mode) -> Page {
    Document::open(fixture(name), "").unwrap().read_page(0, mode, &OCR).unwrap()
}

fn open_error(data: Vec<u8>, password: &str) -> Error {
    Document::open(data, password).err().expect("the document should be rejected")
}

#[track_caller]
fn assert_table(page: &Page) {
    let spans: Vec<&str> = page.lines.iter().flatten().map(|span| span.text.as_str()).collect();
    for expected in TABLE {
        assert!(spans.contains(&expected), "{expected:?} is missing in {spans:?}");
    }
    for span in page.lines.iter().flatten() {
        let [x0, y0, x1, y1] = span.bbox;
        assert!(x0 >= 0.0 && x0 < x1 && x1 <= page.width, "{span:?}");
        assert!(y0 >= 0.0 && y0 < y1 && y1 <= page.height, "{span:?}");
    }
}

#[track_caller]
fn assert_near(value: f32, expected: f32) {
    assert!((value - expected).abs() < 6.0, "{value} is not near {expected}");
}

#[test]
fn pdf_with_text_is_exact() {
    let document = Document::open(fixture("text.pdf"), "").unwrap();
    assert_eq!(document.page_count(), 2);
    let page = document.read_page(0, Mode::Auto, &OCR).unwrap();
    assert_eq!(page.source, Source::Text);
    assert_eq!(
        page.text(),
        "Convenio de Comisión 6627\n\
         Ruta  Comisión  Monto  Desde\n\
         Bogotá  8,16%  $1.063.424  06/11/2028\n\
         Ñuñoa  3,64%  $1.383.299  19AUG27"
    );
    assert_table(&page);
    assert!(page.lines.iter().flatten().all(|span| span.confidence == 1.0));

    let second = document.read_page(1, Mode::Auto, &OCR).unwrap();
    assert_eq!(second.text(), "Segunda página del convenio");
    assert_eq!(document.read_page(2, Mode::Auto, &OCR), Err(Error::NoSuchPage(2)));
}

#[test]
fn ocr_places_the_text_where_the_pdf_has_it() {
    let (text, ocr) = (read("text.pdf", Mode::Text), read("text.pdf", Mode::Ocr));
    assert_eq!(ocr.source, Source::Ocr);
    assert_table(&ocr);
    let find = |page: &Page| page.lines.iter().flatten().find(|span| span.text == "$1.063.424").unwrap().bbox;
    let (expected, found) = (find(&text), find(&ocr));
    for side in 0..4 {
        assert_near(found[side], expected[side]);
    }
}

#[test]
fn scanned_pdf_uses_ocr_and_ignores_its_invisible_text() {
    let page = read("scan.pdf", Mode::Auto);
    assert_eq!(page.source, Source::Ocr);
    assert_table(&page);
    assert!(!page.text().contains("equivocado"));
    assert!(page.lines.iter().flatten().all(|span| span.confidence > 0.5 && span.confidence <= 1.0));

    assert_eq!(read("scan.pdf", Mode::Text).text(), "");
}

#[test]
fn text_inside_a_picture_is_added_to_the_pdf_text() {
    let page = read("mixed.pdf", Mode::Auto);
    assert_eq!(page.source, Source::Mixed);
    assert_table(&page);
    let exact: Vec<_> = page.lines.iter().flatten().filter(|span| span.confidence == 1.0).collect();
    assert_eq!(exact.len(), 13, "the PDF text is neither lost nor repeated");
    let text = page.text();
    assert!(text.ends_with("21/10/2028"), "{text}");
    assert!(!read("mixed.pdf", Mode::Text).text().contains("21/10/2028"));
}

#[test]
fn png() {
    let page = read("page.png", Mode::Auto);
    assert_eq!((page.source, page.width, page.height), (Source::Ocr, 1190.0, 1684.0));
    assert_table(&page);
}

#[test]
fn jpeg_is_turned_upright_by_its_exif() {
    let page = read("turned.jpg", Mode::Auto);
    assert_eq!((page.source, page.width, page.height), (Source::Ocr, 1190.0, 1684.0));
    assert_table(&page);
}

#[test]
fn blank_page_has_no_text() {
    for mode in [Mode::Auto, Mode::Text, Mode::Ocr] {
        assert_eq!(read("blank.pdf", mode).lines, Vec::<Vec<_>>::new());
    }
}

#[test]
fn locked_pdf_needs_its_password() {
    assert_eq!(open_error(fixture("locked.pdf"), ""), Error::Password);
    assert_eq!(open_error(fixture("locked.pdf"), "wrong"), Error::Password);
    let document = Document::open(fixture("locked.pdf"), "changeme").unwrap();
    assert_table(&document.read_page(0, Mode::Auto, &OCR).unwrap());
}

#[test]
fn corrupt_files_are_rejected() {
    assert_eq!(open_error(vec![], ""), Error::UnsupportedFormat);
    assert_eq!(open_error(b"just some text".to_vec(), ""), Error::UnsupportedFormat);
    assert_eq!(open_error(b"%PDF-1.7\nnot really a PDF".to_vec(), ""), Error::InvalidPdf);
    for name in ["page.png", "turned.jpg"] {
        let mut data = fixture(name);
        data.truncate(60);
        assert!(matches!(open_error(data, ""), Error::InvalidImage(_)), "{name}");
    }
}

/// Damage in the middle of a file may be readable or not, but never a crash.
#[test]
fn damaged_files_do_not_crash() {
    for name in ["text.pdf", "scan.pdf", "mixed.pdf", "locked.pdf", "page.png", "turned.jpg"] {
        let data = fixture(name);
        for part in 1..8 {
            let at = data.len() * part / 8;
            let mut broken = data.clone();
            broken[at..(at + 40).min(data.len())].fill(0xff);
            for data in [data[..at].to_vec(), broken] {
                if let Ok(document) = Document::open(data, "changeme") {
                    let _ = document.read_page(0, Mode::Text, &OCR);
                }
            }
        }
    }
}

#[test]
fn huge_images_are_rejected_before_decoding() {
    assert_eq!(open_error(fixture("huge.png"), ""), Error::TooLarge);

    let mut jpeg = fixture("turned.jpg");
    let frame = jpeg.windows(2).position(|marker| marker == [0xff, 0xc0]).unwrap();
    jpeg[frame + 5..frame + 9].copy_from_slice(&[0xff, 0x00, 0xff, 0x00]);
    assert_eq!(open_error(jpeg, ""), Error::TooLarge);
}
