import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { appendFile, cp, mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { promisify } from 'node:util';

import { createReader } from '../dist/index.js';
import type { ErrorCode, Reader } from '../dist/index.js';

const DIST = new URL('../dist/', import.meta.url);
const fixture = (name: string) => readFile(new URL(`../../tests/fixtures/${name}`, import.meta.url));
const failsWith = (code: ErrorCode) => (error: unknown) => (error as { code?: string }).code === code;

async function assertReads(reader: Reader): Promise<void> {
  const { pages } = await reader.read(await fixture('page.png'));
  assert.match(pages[0]?.text ?? '', /Ñuñoa {2}3,64% {2}\$1\.383\.299 {2}19AUG27/);
}

/** A PDF whose picture claims to have 2^62 pixels: it keeps the reader busy for ever. */
function endless(): Uint8Array {
  const stream = (head: string, body: string) => `<<${head}/Length ${body.length}>>stream\n${body}\nendstream`;
  const objects = [
    '<</Type/Catalog/Pages 2 0 R>>',
    '<</Type/Pages/Kids[3 0 R]/Count 1>>',
    '<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R/Resources<</XObject<</I 5 0 R>>>>>>',
    stream('', '595 0 0 842 0 0 cm /I Do'),
    stream(
      '/Type/XObject/Subtype/Image/Width 2147483647/Height 2147483647/ColorSpace/DeviceRGB/BitsPerComponent 8',
      'x'.repeat(1000),
    ),
  ];
  const body = objects.map((object, index) => `${index + 1} 0 obj\n${object}\nendobj\n`).join('');
  return new TextEncoder().encode(`%PDF-1.7\n${body}trailer<</Size 6/Root 1 0 R>>\n%%EOF`);
}

// No known document crashes the module, so a copy of the package breaks on request: each of these
// contents fails in the way its name says. The first one is a real trap in the real module.
const FAULTS = `
const instantiate = WebAssembly.instantiate;
WebAssembly.instantiate = async (...input) => {
  const { exports } = await instantiate(...input);
  const open = (data, len, ...password) => {
    const text = new TextDecoder().decode(new Uint8Array(exports.memory.buffer, data, len).slice(0, 20));
    if (text === 'TRAP') return exports.open(0xfffffff0, 1000, ...password);
    if (text === 'EXIT') process.exit(1);
    if (text === 'THROW') setImmediate(() => { throw new Error('uncaught'); });
    if (text === 'THROW') Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 10);
    return exports.open(data, len, ...password);
  };
  return { exports: { ...exports, open } };
};
`;

let folder: string;
let createFaulty: typeof createReader;

before(async () => {
  folder = await mkdtemp(join(tmpdir(), 'lightocr-'));
  await cp(DIST, join(folder, 'dist'), { recursive: true });
  await cp(new URL('../package.json', DIST), join(folder, 'package.json'));
  await appendFile(join(folder, 'dist/worker.js'), FAULTS);
  ({ createReader: createFaulty } = await import(pathToFileURL(join(folder, 'dist/index.js')).href));
});
after(() => rm(folder, { recursive: true, force: true }));

test('a read works after a crash of the module', async (t) => {
  const reader = createFaulty();
  t.after(() => reader.close());
  const crash = new TextEncoder().encode('TRAP');
  await assertReads(reader);
  for (let i = 0; i < 2; i += 1) {
    await assert.rejects(reader.read(crash), (error: Error & { code: string }) => {
      assert.equal(error.code, 'INTERNAL');
      assert.match(error.message, /memory access out of bounds/);
      return true;
    });
    await assertReads(reader);
  }
});

test('a read works after the thread dies', async (t) => {
  const reader = createFaulty();
  t.after(() => reader.close());
  await assert.rejects(reader.read(new TextEncoder().encode('EXIT')), failsWith('INTERNAL'));
  await assertReads(reader);
});

test('a crash does not affect the reads already waiting', async (t) => {
  const reader = createFaulty();
  t.after(() => reader.close());
  const results = await Promise.allSettled([
    reader.read(new TextEncoder().encode('TRAP')),
    assertReads(reader),
    reader.read(new TextEncoder().encode('EXIT')),
    assertReads(reader),
  ]);
  assert.deepEqual(results.map((result) => result.status), ['rejected', 'fulfilled', 'rejected', 'fulfilled']);
});

test('a read works after a timeout in the middle of the work', async (t) => {
  const reader = createReader();
  t.after(() => reader.close());
  await assertReads(reader);
  for (let i = 0; i < 2; i += 1) {
    const started = performance.now();
    await assert.rejects(reader.read(endless(), { timeoutMs: 300 }), failsWith('TIMEOUT'));
    assert.ok(performance.now() - started < 2_000, 'the read ends close to its limit');
    await assertReads(reader);
  }
});

test('the timeout does not count the wait for earlier reads', async (t) => {
  const reader = createReader();
  t.after(() => reader.close());
  const slow = reader.read(endless(), { timeoutMs: 1_500 });
  const waiting = reader.read(await fixture('text.pdf'), { timeoutMs: 1_000 });
  await assert.rejects(slow, failsWith('TIMEOUT'));
  assert.equal((await waiting).pageCount, 2);
});

test('close() stops the reads in progress and rejects later ones', async () => {
  const reader = createReader();
  const working = reader.read(endless());
  const waiting = reader.read(await fixture('text.pdf'));
  const outcomes = Promise.allSettled([working, waiting]);
  await sleep(200);
  await reader.close();
  for (const outcome of await outcomes) {
    assert.ok(outcome.status === 'rejected' && failsWith('CLOSED')(outcome.reason));
  }
  await assert.rejects(reader.read(await fixture('text.pdf')), failsWith('CLOSED'));
  await reader.close();
});

const run = promisify(execFile);
const script = (body: string) =>
  run(process.execPath, ['--expose-gc', '--input-type=module', '-e', `
    import { readFile } from 'node:fs/promises';
    import { setTimeout as sleep } from 'node:timers/promises';
    import { createReader } from ${JSON.stringify(new URL('index.js', DIST).href)};
    const page = await readFile(new URL(${JSON.stringify(new URL('../../tests/fixtures/page.png', DIST).href)}));
    const megabytes = async () => { gc(); await sleep(100); return process.memoryUsage().rss / 2 ** 20; };
    ${body}`], { timeout: 60_000 });

test('close() gives the memory back', async (t) => {
  const { stdout } = await script(`
    const before = await megabytes();
    const use = async () => {
      const reader = createReader();
      await reader.read(page);
      const open = await megabytes();
      await reader.close();
      return { open, closed: await megabytes() };
    };
    const first = await use();
    let last;
    for (let i = 0; i < 9; i += 1) last = await use();
    console.log(JSON.stringify({ before, first, last }));
  `);
  const { before, first, last } = JSON.parse(stdout) as Record<'first' | 'last', { open: number; closed: number }> & { before: number };
  t.diagnostic(`MB: ${before.toFixed(0)} before, ${first.open.toFixed(0)} open, ${first.closed.toFixed(0)} closed; ` +
    `tenth reader: ${last.open.toFixed(0)} open, ${last.closed.toFixed(0)} closed`);
  const used = first.open - before;
  assert.ok(used > 50, 'a reader must use enough memory for the test to mean something');
  assert.ok(first.closed - before < used * 0.35, `${first.closed} MB after closing`);
  assert.ok(last.closed - first.closed < used * 0.35, `grew to ${last.closed} MB after ten readers`);
});

test('an idle reader lets the process end', async () => {
  const { stdout } = await script(`
    await createReader().read(page);
    console.log('done');
  `);
  assert.equal(stdout, 'done\n');
});
