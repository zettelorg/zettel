import type { Editor } from "@tiptap/core";
import type * as Y from "yjs";

import { docOf } from "./doc";
import { type PageRecord, recordOf } from "./record";
import type { FileStore } from "./store";

/** What the file blocks of an editor are given by the app around it. */
export interface FilesContext {
  /** `null` for a document without a server: nothing can be added, and blocks show their text. */
  files: FileStore | null;
}

export const createFiles = (files: FileStore | null): FilesContext => ({ files });

/** The files of the page an editor shows: where they are stored, and what is known of them. */
export interface PageFiles {
  doc: Y.Doc;
  store: FileStore;
  record: PageRecord;
}

/**
 * The files of an editor's page, or `null` for a page that has none: one without a server, or a
 * document that is shared with nobody and so has nowhere to keep what arrives late.
 */
export function pageFilesOf(editor: Editor, files: FileStore | null): PageFiles | null {
  const doc = editor.isDestroyed ? null : docOf(editor);
  return doc && files ? { doc, store: files, record: recordOf(doc) } : null;
}
