# lightocr

Ultra-light document reader in pure Rust, compiled to WebAssembly for Node.js: the exact text of PDF
pages that have it, OCR for scans and photos, and where every piece of text sits on the page.

- **PDF text first.** A page with real text is read in about 1 ms, exactly. OCR runs only where
  it is needed: scanned pages, and pictures pasted inside a text page.
- **Positions and confidence.** Every span comes with its box and a confidence, so the text can be
  used to check data extracted by a language model.
- **No native binaries.** One `.wasm` file and the models: 8.6 MB to download and nothing to compile
  when installing. The same package ran on macOS and on Linux, x64 and ARM.
- **Out of the main thread.** Reading runs in a worker thread; a timeout or a crash only costs that
  read.

## Install

```sh
npm install lightocr
```

Node.js 22.12 or newer. ESM and CommonJS, with TypeScript types.

## Use

```ts
import { createReader, ReadError } from 'lightocr';

const reader = createReader();
const { pageCount, pages } = await reader.read(bytes, {
  pages: [1, 2],        // page numbers from 1; all of them by default
  mode: 'auto',         // 'auto' | 'text' (never OCR) | 'ocr' (always)
  password: 'secret',   // for a locked PDF
  timeoutMs: 60_000,    // recommended for documents you do not control
});

for (const page of pages) {
  page.source;  // 'text' (exact), 'ocr' (may have mistakes) or 'mixed' (text plus OCR of its pictures)
  page.text;    // one line per row, two spaces between spans
  for (const line of page.lines) {
    for (const { text, bbox: [x0, y0, x1, y1], confidence } of line) {
      // bbox from the top left, in points for a PDF and pixels for an image; confidence is 1 for PDF text
    }
  }
}
await reader.close(); // frees the thread and its memory
```

Inputs are PDF, PNG and JPEG (phone photos are turned upright using their EXIF orientation).
Errors are `ReadError` with a `code`: `UNSUPPORTED_FORMAT`, `INVALID_PDF`, `INVALID_IMAGE`, `PASSWORD`,
`TOO_LARGE` (over 60 megapixels), `NO_SUCH_PAGE`, `MODEL`, `TIMEOUT`, `CLOSED` or `INTERNAL`. After `TIMEOUT` or
`INTERNAL` the next read starts a new thread and works.

A reader reads one document at a time, in order; reads sent at the same time wait their turn. To
read in parallel, create several readers: each one takes its own memory.

### From Rust

```rust
use lightocr::{Document, Mode, Ocr};

let ocr = Ocr::new(std::fs::read("models/pp-ocrv6_tiny_det.onnx")?, std::fs::read("models/pp-ocrv6_tiny_rec.onnx")?,
                   &std::fs::read_to_string("models/ppocrv6_tiny_dict.txt")?)?;
let document = Document::open(std::fs::read("convenio.pdf")?, "")?;
let page = document.read_page(0, Mode::Auto, &ocr)?;
println!("{}", page.text());
```

`cargo run --release --example read -- FILE...` prints the text of each page.

## Measured

Apple M4, Node 22, one reader, invented one-page documents. Details and the script in
[`bench/results.md`](bench/results.md).

| | Time per page (median) | Peak memory of the process |
|---|---|---|
| PDF with text | 1.2 ms | 143 MB |
| Clean A4 image, 150 dpi | 2.2 s | 252 MB |
| Bad scan (JPEG, blurred, tilted) | 2.0 s | 257 MB |
| 24 megapixel photo | 2.6 s | 329 MB |
| 200 OCR pages in a row | 2.5 s | 252 MB, no growth |

- Package: 8.6 MB compressed (WebAssembly 2.8 MB, models 5.7 MB), 14 MB installed.
- OCR uses one core. While it works, the main thread kept running with pauses of 1.7 ms at most.
- After `close()` the process went from 239 MB back to 97 MB; ten readers opened and closed in a row
  ended at 101 MB.
- Text of 21 real PDFs compared with `pdftotext`, read only locally: every date (79) and percentage
  (121) found, and 4,555 of 4,555 words.
- OCR on four invented documents, 344 data each: 340 found on clean images, 273 on bad scans.
  Dates: 100 of 100 in both.

## Limits

- **OCR makes mistakes,** above all on bad scans: in the measurements above, single letters were
  read in 1 case out of 48 and percentages in 35 out of 48. Use the text to check data, not as the
  only source.
- **Latin script only,** tested with Spanish and English. Pages turned 90 or 180 degrees are only
  turned upright when a JPEG says so in its EXIF data.
- **No browser build** yet: Node.js only.
- **Windows** is untested, and Linux was tested in Docker (Debian and Alpine, ARM and x64).
- About 2 seconds of one core per OCR page: plan the number of readers by the volume you expect.
- Without `timeoutMs` a read has no time limit, and a hostile PDF can keep a reader busy.

## License

MIT or Apache-2.0, at your option. The OCR models are PP-OCRv6 tiny from
[PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) (Apache-2.0), converted to ONNX by
[oar-ocr](https://github.com/GreatV/oar-ocr) (Apache-2.0); see [`NOTICE`](NOTICE). The licenses of the
Rust crates inside the WebAssembly module are in [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md).
