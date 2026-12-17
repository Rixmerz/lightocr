// Starts dist/ over with the WebAssembly module and the OCR models, and copies the license files.
import { cpSync, mkdirSync, rmSync } from 'node:fs';

const at = (path) => new URL(`../${path}`, import.meta.url);

rmSync(at('dist'), { recursive: true, force: true });
mkdirSync(at('dist'));
cpSync(at('../target/wasm32-unknown-unknown/release/lightocr.wasm'), at('dist/lightocr.wasm'));
cpSync(at('../models'), at('dist/models'), { recursive: true });
for (const name of ['LICENSE-MIT', 'LICENSE-APACHE', 'NOTICE', 'THIRD_PARTY_LICENSES.md']) {
  cpSync(at(`../${name}`), at(name));
}
