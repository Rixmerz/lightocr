/**
 * - `text`: the PDF's own text, exact.
 * - `ocr`: recognized from pixels, so it may contain mistakes.
 * - `mixed`: the PDF's own text plus OCR of the pictures on the page. A span with confidence 1 is
 *   exact.
 */
export type Source = 'text' | 'ocr' | 'mixed';

/**
 * - `auto`: the PDF's text when the page has it, and OCR for what is only in pictures.
 * - `text`: never run OCR; a scanned page comes back empty.
 * - `ocr`: always run OCR.
 */
export type Mode = 'auto' | 'text' | 'ocr';

/** A run of text without wide gaps: a phrase or a table cell. */
export interface Span {
  text: string;
  /** `[x0, y0, x1, y1]`, origin at the top left, in the units of the page size. */
  bbox: [number, number, number, number];
  /** 1 for PDF text; the mean character probability, from 0 to 1, for OCR. */
  confidence: number;
}

export interface Page {
  /** Starts at 1. */
  number: number;
  source: Source;
  /** Points for a PDF, pixels for an image. */
  width: number;
  height: number;
  /** One line of text per line, with two spaces between spans. */
  text: string;
  /** Top to bottom; the spans of a line go left to right. */
  lines: Span[][];
}

export interface ReadResult {
  /** Pages in the document, read or not. */
  pageCount: number;
  /** In the order they were asked for. */
  pages: Page[];
}

export interface ReadOptions {
  /** Page numbers, starting at 1. All of them by default. */
  pages?: number[];
  /** `auto` by default. */
  mode?: Mode;
  /** For a locked PDF. */
  password?: string;
  /** Limit for reading this document, not counting the wait for earlier ones. None by default. */
  timeoutMs?: number;
}

export type ErrorCode =
  | 'UNSUPPORTED_FORMAT'
  | 'INVALID_PDF'
  | 'INVALID_IMAGE'
  /** The PDF needs a password, or the one given is wrong. */
  | 'PASSWORD'
  /** The image has too many pixels. */
  | 'TOO_LARGE'
  | 'NO_SUCH_PAGE'
  | 'MODEL'
  | 'TIMEOUT'
  /** The reader was closed. */
  | 'CLOSED'
  /** The document made the reader fail. Later reads still work. */
  | 'INTERNAL';
