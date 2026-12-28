import type { Editor } from "@tiptap/core";

import type { BlockId } from "@/api/types";

import { blockWithId, canEdit } from "../steps";
import { type FilesContext, pageFilesOf } from "./context";
import type { FileBlockKind } from "./kinds";
import { choose, type Placed } from "./place";
import { upload } from "./uploads";

/**
 * Sends the files of blocks that were made for them before this was fetched: each into its own
 * block, found by its id wherever it is by now. A block that is gone gets no file, and a page that
 * may no longer be changed gets none either.
 */
export function sendFiles(editor: Editor, context: FilesContext, placed: readonly Placed[]): void {
  const page = canEdit(editor) ? pageFilesOf(editor, context.files) : null;
  if (!page) return;
  for (const { id, file } of placed) {
    if (blockWithId(editor, id)) upload(page.doc, page.store, id, file);
  }
}

/** The picker of an empty block: the file goes into that block, if it is still there by then. */
export function pickInto(
  editor: Editor,
  context: FilesContext,
  block: BlockId,
  kind: FileBlockKind,
): void {
  if (!canEdit(editor)) return;
  choose(kind, false, ([file]) => {
    const page = canEdit(editor) ? pageFilesOf(editor, context.files) : null;
    if (file && page && blockWithId(editor, block)) upload(page.doc, page.store, block, file);
  });
}
