import { parseId } from "@/api/boundary";
import type { FileId, StoredFile } from "@/api/types";

import { createStore, type Store } from "../store";
import type { FileStore } from "./store";

/** A file on its way to the page, or one that did not get there. Never part of the document. */
export type Upload =
  | {
      is: "uploading";
      file: File;
      /** The picture as the browser holds it, to show until the server has it. */
      preview: string | null;
      sent: number;
      stop: () => void;
    }
  | { is: "failed"; file: File; preview: string | null; why: string };

/** The files of the page as far as they are known: `null` until the server has said. */
export type Known = ReadonlyMap<FileId, StoredFile> | null;

/**
 * What the file blocks of one editor share. Uploads are kept by the id of their block, so a block
 * that somebody moves meanwhile is still found when its file has arrived.
 */
export interface FilesContext {
  /** `null` for a document without a server: nothing can be added, and blocks show their text. */
  files: FileStore | null;
  uploads: Store<ReadonlyMap<string, Upload>>;
  known: Store<Known>;
  /** The files this editor put into blocks, by block id, to put them there again after a move. */
  placed: Map<string, StoredFile>;
  /** Files that the list did not have, and that it was asked for once more. */
  sought: Set<FileId>;
  /** Whether the list is being asked for, and when a failed asking may be repeated. */
  asking: boolean;
  askAgainAt: number;
}

export const createFiles = (files: FileStore | null): FilesContext => ({
  files,
  uploads: createStore<ReadonlyMap<string, Upload>>(new Map()),
  known: createStore<Known>(null),
  placed: new Map(),
  sought: new Set(),
  asking: false,
  askAgainAt: 0,
});

/** After a list that did not come, the server is left alone for this long. */
const PATIENCE = 10_000;

/**
 * Makes sure the page's files are known, this one among them. A file that the list lacks may have
 * been added by somebody else since, so the list is asked for once more before the file counts as
 * missing. Until the server has answered, and if it never does, every file counts as there.
 */
export function seek(context: FilesContext, id: FileId): void {
  const { files } = context;
  const known = context.known.get();
  if (!files || context.asking || Date.now() < context.askAgainAt) return;
  if (known !== null && (known.has(id) || context.sought.has(id))) return;
  if (known !== null) context.sought.add(id);
  context.asking = true;
  files.list().then(
    (list) => {
      context.asking = false;
      const listed = list.map((file) => [file.id, file] as const);
      // What arrived while the list was on its way is on the page as well.
      context.known.set(new Map([...(context.known.get() ?? []), ...listed]));
    },
    () => {
      context.asking = false;
      context.askAgainAt = Date.now() + PATIENCE;
    },
  );
}

/** Whether the page is known not to have the file. */
export const isMissing = (context: FilesContext, known: Known, id: FileId): boolean =>
  known !== null && !known.has(id) && context.sought.has(id) && !context.asking;

/** A file that has just arrived is on the page, whatever the list said before. */
export function nowKnown(context: FilesContext, file: StoredFile): void {
  context.known.set(new Map([...(context.known.get() ?? []), [file.id, file]]));
}

/** The id in a block's attribute, if it is one. A document may hold anything there. */
export const fileIdOf = (stored: unknown): FileId | null =>
  typeof stored === "string" ? parseId("FileId", stored) : null;

/** Sets or clears the upload of a block, and frees the picture of the one before. */
export function setUpload(context: FilesContext, block: string, upload: Upload | null): void {
  const all = new Map(context.uploads.get());
  const before = all.get(block);
  if (before?.preview != null && before.preview !== upload?.preview) {
    URL.revokeObjectURL(before.preview);
  }
  if (upload) all.set(block, upload);
  else all.delete(block);
  context.uploads.set(all);
}
