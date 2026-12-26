import type { Editor } from "@tiptap/core";
import type { Node, Schema } from "@tiptap/pm/model";
import type { Command } from "@tiptap/pm/state";

import { showToast } from "@/ui";

import { readBlocks, subtreeEnd } from "../../flat/model";
import { createRandomId } from "../../schema/ids";
import { insertBeside } from "../slash/insert";
import { blockWithId, canEdit, runAsStep } from "../steps";
import { type FilesContext, pageFilesOf } from "./context";
import { upload } from "./uploads";

export type FileBlockKind = "image" | "file";

const kindOf = (file: File): FileBlockKind => (file.type.startsWith("image/") ? "image" : "file");

/** A file with the block that is made for it. The id is made here, to find the block again. */
interface Made {
  id: string;
  file: File;
}

/** Empty until the file has arrived: a block never names a file that the page does not have. */
const blockFor = (schema: Schema, { id, file }: Made, indent: number): Node =>
  schema.node(kindOf(file), { id, indent });

/** Below the block at `index` and its children, at its depth. */
const putBelow =
  (index: number, made: readonly Made[]): Command =>
  (state, dispatch) => {
    const blocks = readBlocks(state.doc);
    const block = blocks[Math.min(index, blocks.length - 1)];
    const last = block && blocks[subtreeEnd(blocks, block.index) - 1];
    const nodes = made.map((one) => blockFor(state.schema, one, block?.indent ?? 0));
    dispatch?.(state.tr.insert(last?.end ?? 0, nodes).scrollIntoView());
    return true;
  };

/** Beside the block with the caret; from a table or a chosen block, below the block it is in. */
const putAtCaret =
  (made: readonly Made[]): Command =>
  (state, dispatch) => {
    const beside = insertBeside((schema, indent, isEmpty) => [
      ...made.map((one) => blockFor(schema, one, indent)),
      // A line to go on writing in, as after any block that has no text.
      ...(isEmpty ? [] : [schema.node("textBlock", { indent })]),
    ]);
    if (beside(state, dispatch)) return true;
    const { doc, selection } = state;
    const index = doc.resolve(Math.max(selection.from, selection.to - 1)).index(0);
    return putBelow(index, made)(state, dispatch);
  };

const NO_FILES = "Files cannot be added to this page.";

/**
 * Puts files on the page: a block for each, next to the block with the caret or below the block at
 * `below`, never in place of one, and then the uploads. One undo takes the blocks away again. On a
 * page that may only be read nothing is made and nothing is sent.
 */
export function insertFiles(
  editor: Editor,
  context: FilesContext,
  files: readonly File[],
  below?: number,
): void {
  if (files.length === 0 || !canEdit(editor)) return;
  const page = pageFilesOf(editor, context.files);
  if (!page) {
    showToast({ title: NO_FILES });
    return;
  }
  const made = files.map((file) => ({ id: createRandomId(), file }));
  const put = below === undefined ? putAtCaret(made) : putBelow(below, made);
  if (!runAsStep(editor, "files", put)) return;
  for (const { id, file } of made) upload(page.doc, page.store, id, file);
}

/** Lets the person choose files, and calls back with them. Choosing none calls nobody. */
function choose(kind: FileBlockKind, multiple: boolean, chosen: (files: File[]) => void): void {
  const input = document.createElement("input");
  input.type = "file";
  input.hidden = true;
  input.multiple = multiple;
  if (kind === "image") input.accept = "image/*";
  input.addEventListener("change", () => {
    chosen([...(input.files ?? [])]);
    input.remove();
  });
  input.addEventListener("cancel", () => input.remove());
  document.body.append(input);
  input.click();
}

/** The picker for new blocks, as the menu of blocks opens it. */
export function pickFiles(editor: Editor, context: FilesContext, kind: FileBlockKind): void {
  if (!canEdit(editor)) return;
  if (!pageFilesOf(editor, context.files)) {
    showToast({ title: NO_FILES });
    return;
  }
  choose(kind, true, (files) => {
    if (editor.isDestroyed) return;
    insertFiles(editor, context, files);
    editor.view.focus();
  });
}

/** The picker of an empty block: the file goes into that block, if it is still there by then. */
export function pickInto(
  editor: Editor,
  context: FilesContext,
  block: string,
  kind: FileBlockKind,
): void {
  if (!canEdit(editor)) return;
  choose(kind, false, ([file]) => {
    const page = canEdit(editor) ? pageFilesOf(editor, context.files) : null;
    if (file && page && blockWithId(editor, block)) upload(page.doc, page.store, block, file);
  });
}
