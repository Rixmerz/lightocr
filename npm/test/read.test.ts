import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { after, test } from 'node:test';

import { createReader, ReadError } from '../dist/index.js';
import type { ErrorCode, Mode, Page, Reader, ReadOptions, ReadResult, Source, Span } from '../dist/index.js';

const reader: Reader = createReader();
after(() => reader.close());

const fixture = (name: string) => readFile(new URL(`../../tests/fixtures/${name}`, import.meta.url));
const failsWith = (code: ErrorCode) => (error: unknown) => error instanceof ReadError && error.code === code;

async function readPage(name: string, options?: ReadOptions): Promise<Page> {
  const { pages } = await reader.read(await fixture(name), options);
  assert.ok(pages[0]);
  return pages[0];
}

function assertTable(page: Page): void {
  const spans = page.lines.flat();
  const texts = spans.map((span) => span.text);
  for (const text of ['Convenio de Comisión 6627', 'Bogotá', '8,16%', '$1.063.424', '06/11/2028', 'Ñuñoa', '19AUG27']) {
    assert.ok(texts.includes(text), `${text} is missing in ${texts}`);
  }
  for (const { bbox: [x0, y0, x1, y1], confidence } of spans) {
    assert.ok(0 <= x0 && x0 < x1 && x1 <= page.width);
    assert.ok(0 <= y0 && y0 < y1 && y1 <= page.height);
    assert.ok(confidence > 0 && confidence <= 1);
  }
  assert.equal(page.text, page.lines.map((line) => line.map((span) => span.text).join('  ')).join('\n'));
}

// Checked by `tsc`: the public types are exactly these.
type Equal<A, B> = (<T>() => T extends A ? 1 : 2) extends <T>() => T extends B ? 1 : 2 ? true : false;
const exact = <_T extends true>() => undefined;
exact<Equal<Parameters<Reader['read']>, [bytes: Uint8Array, options?: ReadOptions]>>();
exact<Equal<ReturnType<Reader['read']>, Promise<ReadResult>>>();
exact<Equal<ReadOptions, { pages?: number[]; mode?: Mode; password?: string; timeoutMs?: number }>>();
exact<Equal<ReadResult, { pageCount: number; pages: Page[] }>>();
exact<Equal<Page['lines'], Span[][]>>();
exact<Equal<Page['source'], Source>>();
exact<Equal<Source, 'text' | 'ocr' | 'mixed'>>();
exact<Equal<Mode, 'auto' | 'text' | 'ocr'>>();
exact<Equal<Span, { text: string; bbox: [number, number, number, number]; confidence: number }>>();
// @ts-expect-error an unknown mode does not compile
const _badMode: ReadOptions = { mode: 'fast' };
// @ts-expect-error page numbers are numbers
const _badPages: ReadOptions = { pages: ['1'] };
// @ts-expect-error unknown options do not compile
const _badOption: ReadOptions = { page: 1 };

test('a PDF with text gives text, lines, positions, confidence and source', async () => {
  const result = await reader.read(await fixture('text.pdf'));
  assert.equal(result.pageCount, 2);
  assert.deepEqual(result.pages.map((page) => page.number), [1, 2]);
  const [page, second] = result.pages as [Page, Page];
  assert.deepEqual([page.source, page.width, page.height], ['text', 595, 842]);
  assertTable(page);
  assert.ok(page.lines.flat().every((span) => span.confidence === 1));
  assert.equal(second.text, 'Segunda página del convenio');
});

test('scans, pictures and photos', async () => {
  for (const [name, source] of [
    ['scan.pdf', 'ocr'],
    ['mixed.pdf', 'mixed'],
    ['page.png', 'ocr'],
    ['turned.jpg', 'ocr'],
  ] as const) {
    const page = await readPage(name);
    assert.equal(page.source, source, name);
    assertTable(page);
  }
});

test('pages chooses which pages to read, in that order', async () => {
  const bytes = await fixture('text.pdf');
  const numbers = async (pages: number[]) => (await reader.read(bytes, { pages })).pages.map((page) => page.number);
  assert.deepEqual(await numbers([2]), [2]);
  assert.deepEqual(await numbers([2, 1]), [2, 1]);
  assert.deepEqual(await reader.read(bytes, { pages: [] }), { pageCount: 2, pages: [] });
  await assert.rejects(reader.read(bytes, { pages: [1, 3] }), failsWith('NO_SUCH_PAGE'));
});

test('mode forces or forbids OCR', async () => {
  const page = await readPage('text.pdf', { pages: [1], mode: 'ocr' });
  assert.equal(page.source, 'ocr');
  assertTable(page);
  assert.equal((await readPage('scan.pdf', { mode: 'text' })).text, '');
});

test('password opens a locked PDF', async () => {
  const bytes = await fixture('locked.pdf');
  await assert.rejects(reader.read(bytes), failsWith('PASSWORD'));
  await assert.rejects(reader.read(bytes, { password: 'wrong' }), failsWith('PASSWORD'));
  assertTable(await readPage('locked.pdf', { password: 'changeme' }));
});

test('timeoutMs stops a slow read', async () => {
  const bytes = await fixture('page.png');
  await assert.rejects(reader.read(bytes, { timeoutMs: 1 }), failsWith('TIMEOUT'));
  assertTable(await readPage('page.png', { timeoutMs: 60_000 }));
});

test('unreadable documents say why', async () => {
  const read = (text: string) => reader.read(new TextEncoder().encode(text));
  await assert.rejects(read(''), failsWith('UNSUPPORTED_FORMAT'));
  await assert.rejects(read('just some text'), failsWith('UNSUPPORTED_FORMAT'));
  await assert.rejects(read('%PDF-1.7\nnot really'), failsWith('INVALID_PDF'));
  await assert.rejects(reader.read((await fixture('page.png')).subarray(0, 60)), failsWith('INVALID_IMAGE'));
  await assert.rejects(reader.read(await fixture('huge.png')), failsWith('TOO_LARGE'));
});

test('wrong arguments are rejected', async () => {
  const bytes = await fixture('blank.pdf');
  for (const options of [{ pages: [0] }, { pages: [1.5] }, { mode: 'fast' }, { password: 1 }, { timeoutMs: 0 }]) {
    await assert.rejects(reader.read(bytes, options as ReadOptions), TypeError);
  }
  await assert.rejects(reader.read('text' as unknown as Uint8Array), TypeError);
});

test('the bytes passed in are left untouched', async () => {
  const bytes = new Uint8Array(await fixture('text.pdf'));
  const copy = bytes.slice();
  await reader.read(bytes);
  assert.deepEqual(bytes, copy);
});
