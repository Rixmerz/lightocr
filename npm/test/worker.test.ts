import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';

import { createReader } from '../dist/index.js';

/** Runs `work` and gives how long it took and the longest time this thread went without a turn. */
async function longestPause(work: () => Promise<unknown>): Promise<{ took: number; pause: number }> {
  const started = performance.now();
  let last = started;
  let pause = 0;
  const tick = () => {
    const now = performance.now();
    pause = Math.max(pause, now - last);
    last = now;
  };
  const ticker = setInterval(tick, 1);
  try {
    await work();
    tick();
    return { took: performance.now() - started, pause };
  } finally {
    clearInterval(ticker);
  }
}

test('the main thread keeps running during OCR', async (t) => {
  const bytes = await readFile(new URL('../../tests/fixtures/page.png', import.meta.url));
  const reader = createReader();
  t.after(() => reader.close());
  await reader.read(bytes); // Leaves out the start of the thread.

  const { took, pause } = await longestPause(async () => {
    const { pages } = await reader.read(bytes, { mode: 'ocr' });
    assert.equal(pages[0]?.source, 'ocr');
    assert.match(pages[0].text, /06\/11\/2028/);
  });
  t.diagnostic(`OCR took ${took.toFixed(0)} ms; the longest pause was ${pause.toFixed(1)} ms`);
  assert.ok(took > 100, 'OCR must take long enough for the test to mean something');
  assert.ok(pause < took / 4, `paused ${pause} ms of ${took}`);
});

test('the measurement notices a blocked thread', async () => {
  const { pause } = await longestPause(async () => {
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 200);
  });
  assert.ok(pause >= 190, `${pause}`);
});
