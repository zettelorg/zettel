import type * as Y from "yjs";

import { errorMessage } from "@/api/errors";

import { nowKnown } from "./known";
import { holderOf, type PageRecord, recordOf, settle, type Upload } from "./record";
import type { FileStore } from "./store";

type Running = Extract<Upload, { is: "uploading" }>;

const isStopped = (error: unknown): boolean =>
  error instanceof DOMException && error.name === "AbortError";

const previewOf = (file: File): string | null =>
  file.type.startsWith("image/") ? URL.createObjectURL(file) : null;

const isSame = (now: Upload | undefined, running: Running): boolean =>
  now?.is === "uploading" && now.stop === running.stop;

/** Writes how far an upload is, as long as it is still the upload of its block. */
function tell(record: PageRecord, block: string, running: Running): void {
  const all = record.uploads.get();
  if (isSame(all.get(block), running)) record.uploads.set(new Map(all).set(block, running));
}

/**
 * Ends an upload in whatever way: its picture is given back to the browser, and its block shows
 * what `left` says, or nothing more. An upload that another one has replaced ends unseen.
 */
function end(record: PageRecord, block: string, running: Running, left: Upload | null): void {
  if (running.preview !== null) URL.revokeObjectURL(running.preview);
  const all = new Map(record.uploads.get());
  if (!isSame(all.get(block), running)) return;
  if (left) all.set(block, left);
  else all.delete(block);
  record.uploads.set(all);
}

/**
 * Sends the file for the block with that id, for the document and not for an editor: it goes on
 * when the editor is closed, and when the file has arrived the block is looked up in the document,
 * wherever it is by then. A block that is gone gets nothing, and nothing else is changed for it.
 */
export function upload(doc: Y.Doc, files: FileStore, block: string, file: File): void {
  if (doc.isDestroyed) return;
  const record = recordOf(doc);
  const before = record.uploads.get().get(block);
  if (before?.is === "uploading") before.stop();
  const stopper = new AbortController();
  const stop = () => stopper.abort();
  const first: Running = { is: "uploading", file, preview: previewOf(file), sent: 0, stop };
  record.uploads.set(new Map(record.uploads.get()).set(block, first));
  const progress = (sent: number) => tell(record, block, { ...first, sent });
  files.upload(file, { progress }, stopper.signal).then(
    (stored) => {
      nowKnown(record.known, [stored]);
      record.placed.set(block, stored);
      const now = holderOf(record);
      if (now) settle(now);
      end(record, block, first, null);
    },
    (error: unknown) => {
      const failed: Upload = { is: "failed", file, why: errorMessage(error) };
      end(record, block, first, isStopped(error) ? null : failed);
    },
  );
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
