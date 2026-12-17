import { readFile } from 'node:fs/promises';
import { parentPort } from 'node:worker_threads';

import type { Answer, Job } from './protocol.js';
import type { ErrorCode, Mode, Page, ReadResult } from './types.js';

interface Exports {
  memory: WebAssembly.Memory;
  alloc(len: number): number;
  init(det: number, detLen: number, rec: number, recLen: number, dict: number, dictLen: number): number;
  open(data: number, len: number, password: number, passwordLen: number): number;
  read_page(index: number, mode: number): number;
  output_pointer(): number;
  output_len(): number;
  close(): void;
}

const MODES: Record<Mode, number> = { auto: 0, text: 1, ocr: 2 };

class DocumentError extends Error {
  readonly code: ErrorCode;

  constructor(code: ErrorCode, message: string) {
    super(message);
    this.code = code;
  }
}

const file = (name: string) => readFile(new URL(name, import.meta.url));

const assets = Promise.all([
  file('lightocr.wasm').then((bytes) => WebAssembly.compile(bytes)),
  file('models/pp-ocrv6_tiny_det.onnx'),
  file('models/pp-ocrv6_tiny_rec.onnx'),
  file('models/ppocrv6_tiny_dict.txt'),
]);

let engine: Exports | undefined;

/** Copies bytes into the module, which frees them. */
function put(wasm: Exports, bytes: Uint8Array): [number, number] {
  const pointer = wasm.alloc(bytes.length);
  new Uint8Array(wasm.memory.buffer).set(bytes, pointer);
  return [pointer, bytes.length];
}

/** The JSON a call left, or the error it reported. */
function answer(wasm: Exports, ok: number): unknown {
  const bytes = new Uint8Array(wasm.memory.buffer, wasm.output_pointer(), wasm.output_len());
  const text = new TextDecoder().decode(bytes);
  const value: unknown = text ? JSON.parse(text) : undefined;
  if (ok) return value;
  const { code, message } = value as { code: ErrorCode; message: string };
  throw new DocumentError(code, message);
}

async function start(): Promise<Exports> {
  const [module, detector, recognizer, characters] = await assets;
  const { exports } = await WebAssembly.instantiate(module, {});
  const wasm = exports as unknown as Exports;
  const models = [...put(wasm, detector), ...put(wasm, recognizer), ...put(wasm, characters)];
  answer(wasm, wasm.init(...(models as Parameters<Exports['init']>)));
  return wasm;
}

async function read({ data, pages, mode, password }: Job): Promise<ReadResult> {
  const wasm = (engine ??= await start());
  try {
    const input = [...put(wasm, data), ...put(wasm, new TextEncoder().encode(password))];
    const pageCount = answer(wasm, wasm.open(...(input as Parameters<Exports['open']>))) as number;
    const numbers = pages ?? Array.from({ length: pageCount }, (_, index) => index + 1);
    const missing = numbers.find((number) => number > pageCount);
    if (missing !== undefined) {
      throw new DocumentError('NO_SUCH_PAGE', `page ${missing} does not exist: the document has ${pageCount}`);
    }
    const result: ReadResult = { pageCount, pages: [] };
    for (const number of numbers) {
      const page = answer(wasm, wasm.read_page(number - 1, MODES[mode])) as Omit<Page, 'number'>;
      result.pages.push({ number, ...page });
    }
    wasm.close();
    return result;
  } catch (error) {
    // A crashed module cannot even close; its thread ends instead.
    if (error instanceof DocumentError) wasm.close();
    throw error;
  }
}

parentPort!.on('message', async (job: Job) => {
  let reply: Answer;
  try {
    reply = { ok: true, result: await read(job) };
  } catch (error) {
    const code = error instanceof DocumentError ? error.code : 'INTERNAL';
    reply = { ok: false, code, message: (error as Error).message };
  }
  parentPort!.postMessage(reply);
});
