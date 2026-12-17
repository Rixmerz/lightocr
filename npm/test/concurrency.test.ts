import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { after, test } from 'node:test';

import { createReader } from '../dist/index.js';
import type { Reader, ReadOptions } from '../dist/index.js';

const fixture = (name: string) => readFile(new URL(`../../tests/fixtures/${name}`, import.meta.url));
const reader = createReader();
after(() => reader.close());

// Each one has an answer of its own.
const CASES: [name: string, options: ReadOptions][] = [
  ['page.png', {}],
  ['text.pdf', { pages: [2] }],
  ['scan.pdf', {}],
  ['text.pdf', { pages: [1] }],
  ['mixed.pdf', {}],
  ['locked.pdf', { password: 'changeme', pages: [2, 1] }],
  ['text.pdf', { pages: [1], mode: 'ocr' }],
  ['blank.pdf', {}],
  ['turned.jpg', {}],
  ['scan.pdf', { mode: 'text' }],
];

/** What each case gives when nothing else is being read. */
async function alone() {
  const results = [];
  for (const [name, options] of CASES) results.push(await reader.read(await fixture(name), options));
  return results;
}

async function together(readers: Reader[], order: number[]) {
  const files = await Promise.all(CASES.map(([name]) => fixture(name)));
  const results = await Promise.all(
    order.map((index, turn) => readers[turn % readers.length]!.read(files[index]!, CASES[index]![1])),
  );
  return order.map((index, turn) => ({ index, result: results[turn] }));
}

test('two simultaneous reads each get their own result', async () => {
  const [image, pdf] = await Promise.all([fixture('page.png'), fixture('text.pdf')]);
  const [slow, fast] = await Promise.all([reader.read(image), reader.read(pdf, { pages: [2] })]);
  assert.deepEqual([slow.pageCount, slow.pages[0]?.source], [1, 'ocr']);
  assert.match(slow.pages[0]!.text, /^Convenio de Comisión 6627\n/);
  assert.deepEqual([fast.pageCount, fast.pages[0]?.source], [2, 'text']);
  assert.equal(fast.pages[0]!.text, 'Segunda página del convenio');
});

test('many simultaneous reads, in one reader and in several', async (t) => {
  const others = [createReader(), createReader()];
  t.after(() => Promise.all(others.map((other) => other.close())));
  const expected = await alone();
  const forwards = CASES.map((_, index) => index);
  const order = [...forwards, ...forwards.toReversed(), ...forwards];
  for (const readers of [[reader], [reader, ...others]]) {
    for (const { index, result } of await together(readers, order)) {
      assert.deepEqual(result, expected[index], `${CASES[index]![0]} with ${readers.length} readers`);
    }
  }
});

test('a read that fails does not change the others', async () => {
  const [image, pdf, locked] = await Promise.all(['page.png', 'text.pdf', 'locked.pdf'].map(fixture));
  const results = await Promise.allSettled([
    reader.read(image!),
    reader.read(locked!),
    reader.read(pdf!, { pages: [2] }),
    reader.read(pdf!, { pages: [9] }),
    reader.read(new Uint8Array()),
    reader.read(pdf!, { pages: [1] }),
  ]);
  const summary = results.map((result) =>
    result.status === 'fulfilled' ? result.value.pages[0]!.text.slice(0, 8) : result.reason.code,
  );
  assert.deepEqual(summary, ['Convenio', 'PASSWORD', 'Segunda ', 'NO_SUCH_PAGE', 'UNSUPPORTED_FORMAT', 'Convenio']);
});

test('what was asked for does not change while it waits', async () => {
  const [image, pdf] = await Promise.all([fixture('page.png'), fixture('text.pdf')]);
  const bytes = new Uint8Array(pdf);
  const options = { pages: [2] };
  const first = reader.read(image);
  const second = reader.read(bytes, options);
  bytes.fill(0);
  options.pages[0] = 1;
  await first;
  assert.equal((await second).pages[0]?.text, 'Segunda página del convenio');
});
