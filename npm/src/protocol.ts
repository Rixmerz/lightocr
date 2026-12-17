import type { ErrorCode, Mode, ReadResult } from './types.js';

export interface Job {
  data: Uint8Array;
  pages: number[] | undefined;
  mode: Mode;
  password: string;
}

export type Answer =
  | { ok: true; result: ReadResult }
  | { ok: false; code: ErrorCode; message: string };
