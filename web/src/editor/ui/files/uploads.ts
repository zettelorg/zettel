import type * as Y from "yjs";

import { ApiError, errorMessage } from "@/api/errors";
import type { BlockId, StoredFile } from "@/api/types";

import { nowKnown } from "./known";
import { originOf, release } from "./origins";
import { holderOf, type PageRecord, recordOf, settle, type Upload } from "./record";
import type { FileStore } from "./store";
import { LONGEST_WAIT, WAITS } from "./waits";

type Running = Extract<Upload, { is: "uploading" }>;

/** How long a server that is asked too often wants to be left alone, at least `wait`. */
function waitFor(error: ApiError, wait: number): number | null {
  const asked = Math.max(wait, (error.retryAfter ?? 0) * 1000);
  return asked > LONGEST_WAIT ? null : asked;
}

/**
 * How long to wait before a file is sent again by itself, or `null` for a failure that is the
 * person's to look at: one that would be the same next time, the last of the tries, or a server
 * that wants to be left alone for longer than anybody should wait without knowing. A server that is
 * asked too often is never asked sooner than it says.
 */
function waitAfter(error: unknown, tries: number): number | null {
  const wait = WAITS[tries];
  if (wait === undefined) return null;
  if (error instanceof ApiError) return error.status === 429 ? waitFor(error, wait) : null;
  // The connection broke.
  return error instanceof TypeError ? wait : null;
}

/**
 * How large a picture is, asked of the file itself: its block is told with the file's id, also when
 * no editor has drawn it by then. A file that is no picture the browser can read has no size.
 */
function measure(record: PageRecord, { file, preview }: Running): void {
  if (preview === null || typeof createImageBitmap !== "function") return;
  createImageBitmap(file).then(
    ({ width, height }) => {
      if (width > 0 && height > 0) record.shapes.set(preview, { width, height });
    },
    () => undefined,
  );
}

const previewOf = (file: File): string | null =>
  file.type.startsWith("image/") ? URL.createObjectURL(file) : null;

/** Whether an upload is still the one the record has: one that was stopped or replaced is not. */
const isSame = (record: PageRecord, key: BlockId, running: Running): boolean => {
  const now = record.uploads.get().get(key);
  return now?.is === "uploading" && now.stop === running.stop;
};

/** Writes how far an upload is, as long as it is still the upload of its block. */
function tell(record: PageRecord, key: BlockId, running: Running): void {
  if (!isSame(record, key, running)) return;
  record.uploads.set(new Map(record.uploads.get()).set(key, running));
}

/**
 * Ends an upload in whatever way: its picture is given back to the browser, and its blocks show
 * what `left` says, or nothing more. An upload that another one has replaced ends unseen.
 */
function end(record: PageRecord, key: BlockId, running: Running, left: Upload | null): void {
  if (!isSame(record, key, running)) return;
  if (running.preview !== null) {
    URL.revokeObjectURL(running.preview);
    record.shapes.delete(running.preview);
  }
  const all = new Map(record.uploads.get());
  if (left) all.set(key, left);
  else all.delete(key);
  record.uploads.set(all);
  if (!left && !record.placed.has(key)) release(record, key);
}

/**
 * The file is on the page: every block that waits for it is given it, in the document that holds
 * the record now. That need not be the one the upload was started for, which may have been given up
 * for another of the same page meanwhile.
 */
function arrive(record: PageRecord, key: BlockId, running: Running, stored: StoredFile): void {
  nowKnown(record.known, [stored]);
  // The picture is the one that was shown while it was sent, and as large.
  const shape = running.preview === null ? undefined : record.shapes.get(running.preview);
  if (shape) record.shapes.set(stored.id, shape);
  record.placed.set(key, stored);
  const now = holderOf(record);
  if (now) settle(now);
  end(record, key, running, null);
}

/**
 * Sends the file for the block with that id, for the document and not for an editor: it goes on
 * when the editor is closed, and when the file has arrived the block is looked up in the document,
 * wherever it is by then, with every copy that was made of it meanwhile. A block that is gone gets
 * nothing, and nothing else is changed for it. A failure that may pass, a broken connection or a
 * server that is asked too often, is tried again by itself after each of `WAITS`.
 */
export function upload(doc: Y.Doc, files: FileStore, block: BlockId, file: File): void {
  if (doc.isDestroyed) return;
  const record = recordOf(doc);
  const key = originOf(record, block);
  const before = record.uploads.get().get(key);
  if (before?.is === "uploading") before.stop();
  const stopper = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const running: Running = {
    is: "uploading",
    file,
    preview: previewOf(file),
    sent: 0,
    isWaiting: false,
    stop: () => {
      clearTimeout(timer);
      stopper.abort();
      end(record, key, running, null);
    },
  };
  record.uploads.set(new Map(record.uploads.get()).set(key, running));
  measure(record, running);
  const progress = (sent: number) => tell(record, key, { ...running, sent });
  const send = (tries: number) => {
    files.upload(file, { progress }, stopper.signal).then(
      (stored) => {
        if (isSame(record, key, running)) arrive(record, key, running, stored);
      },
      (error: unknown) => {
        const wait = isSame(record, key, running) ? waitAfter(error, tries) : null;
        if (wait === null) {
          end(record, key, running, { is: "failed", file, why: errorMessage(error) });
          return;
        }
        tell(record, key, { ...running, isWaiting: true });
        timer = setTimeout(() => {
          tell(record, key, running);
          send(tries + 1);
        }, wait);
      },
    );
  };
  send(0);
}

/** What a live session asks of the files of a document. */
export interface Uploads {
  /** How many files are on their way: uploads that run, and copies from other pages. */
  pending: () => number;
  /** Calls back whenever that may have changed. Returns how to stop. */
  subscribe: (listener: () => void) => () => void;
}

/**
 * The files that are on their way to a document. While there are any, whoever holds the document
 * keeps it open and connected, and asks before the tab is closed: the answer is written into the
 * document, and a document that is gone by then loses the file.
 */
export function uploadsOf(doc: Y.Doc): Uploads {
  const { uploads, copies } = recordOf(doc);
  const count = (all: Iterable<{ is: string }>, is: string) =>
    [...all].filter((one) => one.is === is).length;
  return {
    pending: () =>
      count(uploads.get().values(), "uploading") + count(copies.get().values(), "copying"),
    subscribe: (listener) => {
      const stops = [uploads.subscribe(listener), copies.subscribe(listener)];
      return () => stops.forEach((stop) => stop());
    },
  };
}
