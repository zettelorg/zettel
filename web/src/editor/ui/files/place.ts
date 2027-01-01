import type { Editor } from "@tiptap/core";
import type { Node, Schema } from "@tiptap/pm/model";
import type { Command } from "@tiptap/pm/state";

import type { BlockId } from "@/api/types";

import { showToast } from "@/ui";

import { focusText } from "../../focusText";
import { readBlocks } from "../../flat/model";
import { createRandomId } from "../../schema/ids";
import { insertBeside } from "../slash/insert";
import { belowFamily, canEdit, runAsStep } from "../steps";
import type { FilesContext } from "./context";
import { docOf } from "./doc";
import type { FileBlockKind } from "./kinds";
import { type LazyFiles, sharedFiles } from "./lazy";
import { plainName } from "./names";

const kindOf = (file: File): FileBlockKind => (file.type.startsWith("image/") ? "image" : "file");

/** A file with the block that is made for it. The id is made here, to find the block again. */
export interface Placed {
  id: BlockId;
  file: File;
}

/** Empty until the file has arrived: a block never names a file that the page does not have. */
const blockFor = (schema: Schema, { id, file }: Placed, indent: number): Node =>
  schema.node(kindOf(file), { id, indent });

/** Below the block at `index` and its children, at its depth. */
const putBelow =
  (index: number, placed: readonly Placed[]): Command =>
  (state, dispatch) => {
    const blocks = readBlocks(state.doc);
    const block = blocks[Math.min(index, blocks.length - 1)];
    const nodes = placed.map((one) => blockFor(state.schema, one, block?.indent ?? 0));
    const below = block ? belowFamily(blocks, block) : 0;
    dispatch?.(state.tr.insert(below, nodes).scrollIntoView());
    return true;
  };

/** Beside the block with the caret; from a table or a chosen block, below the block it is in. */
const putAtCaret =
  (placed: readonly Placed[]): Command =>
  (state, dispatch) => {
    const beside = insertBeside((schema, indent, isEmpty) => [
      ...placed.map((one) => blockFor(schema, one, indent)),
      // A line to go on writing in, as after any block that has no text.
      ...(isEmpty ? [] : [schema.node("textBlock", { indent })]),
    ]);
    if (beside(state, dispatch)) return true;
    const { doc, selection } = state;
    const index = doc.resolve(Math.max(selection.from, selection.to - 1)).index(0);
    return putBelow(index, placed)(state, dispatch);
  };

const NO_FILES = "Files cannot be added to this page.";
const CLOSED = "The page was closed before they could be added.";

/** Whether the page keeps files: one without a server, or one shared with nobody, has nowhere to. */
function takesFiles(editor: Editor, context: FilesContext): boolean {
  if (context.files !== null && docOf(editor) !== null) return true;
  showToast({ title: NO_FILES });
  return false;
}

/** Files that somebody gave the page did not get onto it: said at the window's edge. */
function sayLost(files: readonly File[], why: string): void {
  const [first] = files;
  const title =
    first && files.length === 1
      ? `${plainName(first.name)} was not added`
      : `${files.length} files were not added`;
  showToast({ title, description: why, tone: "danger" });
}

/**
 * Puts files on the page: a block for each, next to the block with the caret or below the block at
 * `below`, never in place of one. The blocks stand before this returns, where the page is then, and
 * one undo takes them away again. Only the sending waits for what sends files: each file goes into
 * its own block, wherever that is by then, and a block that is gone by then gets none. Until then
 * the blocks keep their room, and say so when nothing could be fetched; whoever asks again there
 * sends the files after all. On a page that may only be read nothing is made and nothing is sent.
 */
export function insertFiles(
  editor: Editor,
  context: FilesContext,
  files: readonly File[],
  below?: number,
  lazy: LazyFiles = sharedFiles,
): void {
  if (files.length === 0 || !canEdit(editor) || !takesFiles(editor, context)) return;
  const placed = files.map((file) => ({ id: createRandomId(), file }));
  const put = below === undefined ? putAtCaret(placed) : putBelow(below, placed);
  if (!runAsStep(editor, "files", put)) return;
  lazy.whenHere((parts) => {
    if (editor.isDestroyed) sayLost(files, CLOSED);
    else parts.sendFiles(editor, context, placed);
  });
  lazy.demand();
}

/** Lets the person choose files, and calls back with them. Choosing none calls nobody. */
export function choose(
  kind: FileBlockKind,
  multiple: boolean,
  chosen: (files: File[]) => void,
): void {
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

/**
 * The picker for new blocks, as the menu of blocks opens it: within the key press that chose the
 * entry, since a browser opens a picker only for what a person has just done.
 */
export function pickFiles(
  editor: Editor,
  context: FilesContext,
  kind: FileBlockKind,
  lazy: LazyFiles = sharedFiles,
): void {
  if (!canEdit(editor) || !takesFiles(editor, context)) return;
  choose(kind, true, (files) => {
    if (editor.isDestroyed) return;
    insertFiles(editor, context, files, undefined, lazy);
    focusText(editor);
  });
}
