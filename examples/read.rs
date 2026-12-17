//! cargo run --release --example read -- [--ocr] FILE...
use std::time::Instant;
use std::{env, fs};

use lightocr::{Document, Mode, Ocr};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let models = concat!(env!("CARGO_MANIFEST_DIR"), "/models");
    let ocr = Ocr::new(
        fs::read(format!("{models}/pp-ocrv6_tiny_det.onnx"))?,
        fs::read(format!("{models}/pp-ocrv6_tiny_rec.onnx"))?,
        &fs::read_to_string(format!("{models}/ppocrv6_tiny_dict.txt"))?,
    )?;
    let mut mode = Mode::Auto;
    for argument in env::args().skip(1) {
        if argument == "--ocr" {
            mode = Mode::Ocr;
            continue;
        }
        let document = Document::open(fs::read(&argument)?, "")?;
        for index in 0..document.page_count() {
            let started = Instant::now();
            let page = document.read_page(index, mode, &ocr)?;
            eprintln!("{argument} p{} {:?} {:?}", index + 1, page.source, started.elapsed());
            println!("{}", page.text());
        }
    }
    Ok(())
}
