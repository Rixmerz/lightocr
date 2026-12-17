# lightocr

Ultra-light document reader (Rust compiled to WebAssembly): the exact text of PDF pages that have it,
OCR for scans and photos, and where every piece of text sits on the page. No native binaries.

```sh
npm install lightocr
```

```ts
import { createReader } from 'lightocr';

const reader = createReader();
const { pages } = await reader.read(pdfBytes, { mode: 'auto', timeoutMs: 60_000 });
console.log(pages[0].source, pages[0].text); // 'text' | 'ocr' | 'mixed'
console.log(pages[0].lines[0][0]);           // { text, bbox: [x0, y0, x1, y1], confidence }
await reader.close();
```

Node.js 22.12 or newer. About 1 ms per PDF page with text and 2 to 2.5 s per OCR page, with 250 to
330 MB of peak memory. Documentation, measurements and limits: https://github.com/Rixmerz/lightocr

MIT or Apache-2.0. Bundles the PP-OCRv6 tiny models from PaddleOCR (Apache-2.0); see `NOTICE` and
`THIRD_PARTY_LICENSES.md`.
