import { Worker } from 'node:worker_threads';

import type { Answer, Job } from './protocol.js';
import type { ErrorCode, Mode, ReadOptions, ReadResult } from './types.js';

export type * from './types.js';

const MODES: readonly Mode[] = ['auto', 'text', 'ocr'];
/** The longest delay a timer takes. */
const MAX_TIMEOUT = 2 ** 31 - 1;

export class ReadError extends Error {
  readonly code: ErrorCode;

  constructor(code: ErrorCode, message: string) {
    super(message);
    this.name = 'ReadError';
    this.code = code;
  }
}

/**
 * Reads documents in its own thread, one at a time and in order. Make more than one to read in
 * parallel: each takes its own memory.
 */
export interface Reader {
  /** Reads a PDF, PNG or JPEG. Rejects with a {@link ReadError}. */
  read(bytes: Uint8Array, options?: ReadOptions): Promise<ReadResult>;
  /** Stops the thread and frees its memory. Reads in progress reject with `CLOSED`. */
  close(): Promise<void>;
}

function checkOptions(bytes: Uint8Array, { pages, mode, password, timeoutMs }: ReadOptions): void {
  if (!(bytes instanceof Uint8Array)) throw new TypeError('bytes must be a Uint8Array');
  if (pages !== undefined && !(Array.isArray(pages) && pages.every((n) => Number.isInteger(n) && n > 0))) {
    throw new TypeError('pages must be a list of page numbers starting at 1');
  }
  if (mode !== undefined && !MODES.includes(mode)) {
    throw new TypeError(`mode must be one of ${MODES.join(', ')}`);
  }
  if (password !== undefined && typeof password !== 'string') {
    throw new TypeError('password must be a string');
  }
  if (timeoutMs !== undefined && !(timeoutMs > 0 && timeoutMs <= MAX_TIMEOUT)) {
    throw new TypeError(`timeoutMs must be between 1 and ${MAX_TIMEOUT}`);
  }
}

class ThreadReader implements Reader {
  #worker: Worker | undefined;
  #queue: Promise<unknown> = Promise.resolve();
  #closed = false;
  /** Rejects the read in progress. */
  #cancel: ((error: ReadError) => void) | undefined;

  async read(bytes: Uint8Array, options: ReadOptions = {}): Promise<ReadResult> {
    checkOptions(bytes, options);
    const { pages, mode = 'auto', password = '', timeoutMs } = options;
    // Copied now: the caller may reuse its buffer while this read waits for its turn.
    const job: Job = { data: new Uint8Array(bytes), pages: pages && [...pages], mode, password };
    const result = this.#queue.then(() => this.#run(job, timeoutMs));
    this.#queue = result.catch(() => undefined);
    return result;
  }

  async close(): Promise<void> {
    this.#closed = true;
    const stopped = this.#stop();
    this.#cancel?.(new ReadError('CLOSED', 'the reader was closed'));
    await stopped;
  }

  async #stop(): Promise<void> {
    const worker = this.#worker;
    this.#worker = undefined;
    // Without this the process may end, or hang on `await`, before the thread does.
    worker?.ref();
    await worker?.terminate();
  }

  #run(job: Job, timeoutMs: number | undefined): Promise<ReadResult> {
    if (this.#closed) return Promise.reject(new ReadError('CLOSED', 'the reader was closed'));
    // Some of the flags the process started with do not work in a thread, and this one needs none.
    const worker = (this.#worker ??= new Worker(new URL('./worker.js', import.meta.url), { execArgv: [] }));
    let timer: NodeJS.Timeout | undefined;
    let forget: (() => void) | undefined;
    return new Promise<ReadResult>((resolve, reject) => {
      const fail = (error: ReadError) => {
        void this.#stop();
        reject(error);
      };
      const onMessage = (answer: Answer) => {
        if (answer.ok) return resolve(answer.result);
        const error = new ReadError(answer.code, answer.message);
        // After a crash the module's memory cannot be trusted: the next read starts a new thread.
        if (answer.code === 'INTERNAL') fail(error);
        else reject(error);
      };
      const onError = (error: unknown) => fail(new ReadError('INTERNAL', String(error)));
      const onExit = () => fail(new ReadError('INTERNAL', 'the reader thread stopped'));
      worker.on('message', onMessage).on('error', onError).on('exit', onExit);
      forget = () => worker.off('message', onMessage).off('error', onError).off('exit', onExit);
      this.#cancel = reject;
      if (timeoutMs !== undefined) {
        const message = `the document took more than ${timeoutMs} ms`;
        timer = setTimeout(() => fail(new ReadError('TIMEOUT', message)), timeoutMs);
      }
      worker.ref();
      worker.postMessage(job, [job.data.buffer as ArrayBuffer]);
    }).finally(() => {
      clearTimeout(timer);
      this.#cancel = undefined;
      forget?.();
      // An idle reader does not keep the process alive.
      if (this.#worker === worker) worker.unref();
    });
  }
}

/** The thread starts with the first read and stays ready for the next ones until `close()`. */
export function createReader(): Reader {
  return new ThreadReader();
}
